use super::*;
impl Application {
    pub fn git_worker_owned(&self, id: &str, phase: &str, revision: i64) -> Result<()> {
        let operation = self
            .context
            .engine()
            .operation
            .context("missing durable operation")?;
        let result = self.owned_task(operation, || self.git_worker(id, phase, revision));
        let e = self.context.engine();
        Store::open(&e.home.join("data/db.sqlite"))?.finish(
            &e.key,
            operation,
            crate::tasks::worker_outcome(&result),
        )?;
        result
    }

    /// Detached process entry point; outcomes are persisted after each effect.
    pub fn git_worker(&self, id: &str, phase: &str, revision: i64) -> Result<()> {
        let e = self.context.engine();
        let mut g = self.group(id)?;
        ensure!(
            g.generation == self.context.generation().id,
            "group generation changed or legacy identity unknown; prepare a new reviewed group"
        );
        let leases =
            e.git_leases_for(&g.repos.iter().map(|r| r.repo.clone()).collect::<Vec<_>>())?;
        leases.protect_children()?;
        ensure!(
            g.revision == revision,
            "group changed before worker acquired ownership"
        );
        g.phase = format!("{phase} running");
        g.worker_error.clear();
        self.save_group(id, &mut g)?;
        let result = self.git_work(id, phase, g.revision);
        let mut g = self.group(id)?;
        g.phase = format!(
            "{phase} {}",
            if result.is_ok() {
                "completed"
            } else {
                "needs attention"
            }
        );
        g.worker_error = result
            .as_ref()
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default();
        self.save_group(id, &mut g)?;
        result
    }
    fn git_work(&self, id: &str, phase: &str, revision: i64) -> Result<()> {
        let e = self.context.engine();
        let mut g = self.group(id)?;
        ensure!(
            g.revision == revision,
            "group changed before worker acquired ownership"
        );
        let order = submission_order(&e.profile, &e.variant, &g)?;
        // Validate the complete group before starting any effects.
        for repo in &g.repos {
            let path = self.git_path(&repo.repo)?;
            let git = Repository::new(&path);
            ensure!(
                path == repo.path,
                "repository path changed; prepare a new group"
            );
            ensure!(!repo.review.is_empty(), "save/review selections first");
            ensure!(
                git.origin(&repo.remote)? == repo.origin,
                "remote changed; reobserve manually"
            );
            ensure!(
                git.push_origins(&repo.remote)? == repo.origin,
                "push destination changed; reconcile remote configuration before retry"
            );
            if phase == "push" {
                git.remote_tip(&repo.remote, &repo.branch)?;
            }
            if phase == "commit" && repo.commit.is_empty() {
                validate(&path, repo)?;
                let current = git.head()?;
                if current == repo.head {
                    ensure!(
                        review(&path, &repo.files)? == repo.review,
                        "{} changed since review; save and review again",
                        repo.repo
                    );
                    let branch = git.branch()?;
                    ensure!(
                        branch == repo.source_branch || (g.started && branch == repo.branch),
                        "checked-out branch changed since review"
                    );
                    ensure!(
                        branch == repo.branch || git.branch_tip(&repo.branch)?.is_none(),
                        "target branch already exists; select it manually and review again"
                    );
                }
            }
            if phase != "commit" {
                ensure!(
                    !repo.commit.is_empty(),
                    "commit every repository before network effects"
                );
            }
            if phase == "pr" {
                ensure!(
                    repo.pushed && !repo.base.is_empty() && !repo.title.is_empty(),
                    "push first and author a PR title and base before submission"
                );
            }
        }
        if phase == "pr" || phase == "links" {
            self.git_host.authenticate(&e.root)?;
        }
        g.started = true;
        self.save_group(id, &mut g)?;
        let mut failed = false;
        for (index, dependencies) in order {
            let dependency_links = dependencies
                .iter()
                .map(|&dependency| {
                    let repo = &g.repos[dependency];
                    ensure!(
                        !repo.pr.is_empty() && repo.error.is_empty(),
                        "dependency {} has no confirmed PR; resume it before submitting {}",
                        repo.repo,
                        g.repos[index].repo
                    );
                    Ok(format!("- {}: {}", repo.repo, repo.pr))
                })
                .collect::<Result<Vec<_>>>();
            let result = (|| -> Result<()> {
                let repo = &mut g.repos[index];
                let path = self.git_path(&repo.repo)?;
                let git = Repository::new(&path);
                match phase {
                    "commit" if repo.commit.is_empty() => {
                        // A unique trailer permits reconciliation after commit succeeded but
                        // before its result reached SQLite. Never retry a mismatched HEAD.
                        let marker = format!("Locodev-Group: {id}/{}", repo.repo);
                        let current = git.head()?;
                        if current != repo.head {
                            ensure!(
                                git.head_parent()? == repo.head
                                    && git.head_message()?
                                        == format!("{}\n\n{marker}", repo.message.trim_end()),
                                "HEAD changed; manual reconciliation required"
                            );
                            ensure!(
                                git.head_tree()? == repo.tree,
                                "commit tree differs from reviewed selection; manual reconciliation required"
                            );
                            ensure!(
                                git.branch()? == repo.branch,
                                "branch changed; reconcile manually"
                            );
                            repo.commit = current;
                            return Ok(());
                        }
                        ensure!(
                            review(&path, &repo.files)? == repo.review,
                            "{} changed since review; save and review again",
                            repo.repo
                        );
                        let current_branch = git.branch()?;
                        if current_branch != repo.branch {
                            git.create_branch(&repo.branch)?;
                        }
                        if repo.files.is_empty() {
                            ensure!(
                                git.head_tree()? == repo.tree,
                                "commit tree differs from reviewed selection; manual reconciliation required"
                            );
                            ensure!(
                                git.branch()? == repo.branch,
                                "branch changed; reconcile manually"
                            );
                            repo.commit = current;
                            return Ok(());
                        }
                        git.commit_files(
                            &repo.files,
                            &format!("{}\n\n{marker}\n", repo.message.trim_end()),
                        )?;
                        ensure!(
                            git.head_tree()? == repo.tree,
                            "commit hook changed reviewed tree; reconcile manually"
                        );
                        repo.commit = git.head()?;
                    }
                    "push" if !repo.pushed => {
                        ensure!(
                            git.branch_tip(&repo.branch)?.as_deref() == Some(&repo.commit),
                            "local branch moved; prepare another group"
                        );
                        if git.remote_tip(&repo.remote, &repo.branch)?.as_deref()
                            != Some(&repo.commit)
                        {
                            git.push_commit(&repo.remote, &repo.branch, &repo.commit)?;
                        }
                        git.set_upstream(&repo.remote, &repo.branch)?;
                        repo.pushed = true;
                    }
                    "pr" => self.submit_pr(id, repo, &dependency_links?.join("\n"))?,
                    "links" => {}
                    "commit" | "push" => {}
                    _ => anyhow::bail!("unknown worker phase"),
                }
                Ok(())
            })();
            if let Err(error) = result {
                g.repos[index].error = format!("{error:#}");
                if error.is::<lcd_engine::ownership::OwnershipLost>() {
                    self.save_group(id, &mut g)?;
                    return Err(error);
                }
                failed = true;
            } else {
                g.repos[index].error.clear();
            }
            self.save_group(id, &mut g)?;
        }
        if phase == "links" {
            let siblings = g
                .repos
                .iter()
                .map(|r| {
                    format!(
                        "- {}: {}",
                        r.repo,
                        if r.pr.is_empty() { "pending" } else { &r.pr }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            for index in 0..g.repos.len() {
                let repo = &mut g.repos[index];
                if repo.pr.is_empty() {
                    continue;
                }
                let result = (|| -> Result<()> {
                    let path = self.git_path(&repo.repo)?;
                    let original = self.git_host.read_body(&path, &repo.pr)?;
                    let next = links(&original, id, &siblings)?;
                    self.git_host.update_body(&path, &repo.pr, &next)?;
                    repo.linked = true;
                    Ok(())
                })();
                if let Err(error) = result {
                    repo.error = format!("{error:#}");
                    if error.is::<lcd_engine::ownership::OwnershipLost>() {
                        self.save_group(id, &mut g)?;
                        return Err(error);
                    }
                    failed = true;
                } else {
                    repo.error.clear();
                }
                self.save_group(id, &mut g)?;
            }
        }
        ensure!(
            !failed,
            "partial Git outcome retained; show group and repair failed repositories before resuming"
        );
        Ok(())
    }
}
