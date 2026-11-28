use super::*;
impl Application {
    /// Detached process entry point; outcomes are persisted after each effect.
    pub fn git_worker(&self, id: &str, phase: &str, revision: i64) -> Result<()> {
        let e = self.context.engine();
        let leases = e.git_leases()?;
        leases.protect_children()?;
        let mut g = self.group(id)?;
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
        // Validate the complete group before starting any effects.
        for repo in &g.repos {
            let path = self.git_path(&repo.repo)?;
            ensure!(
                path == repo.path,
                "repository path changed; prepare a new group"
            );
            ensure!(!repo.review.is_empty(), "save/review selections first");
            ensure!(
                text(&path, &["remote", "get-url", &repo.remote])? == repo.origin,
                "remote changed; reobserve manually"
            );
            ensure!(
                text(
                    &path,
                    &["remote", "get-url", "--push", "--all", &repo.remote]
                )? == repo.origin,
                "push destination changed; reconcile remote configuration before retry"
            );
            if phase == "push" {
                run(
                    &path,
                    &[
                        "ls-remote",
                        "--heads",
                        &repo.remote,
                        &format!("refs/heads/{}", repo.branch),
                    ],
                )?;
            }
            if phase == "commit" && repo.commit.is_empty() {
                validate(&path, repo)?;
                let current = text(&path, &["rev-parse", "HEAD"])?;
                if current == repo.head {
                    ensure!(
                        review(&path, repo)? == repo.review,
                        "{} changed since review; save and review again",
                        repo.repo
                    );
                    let branch = text(&path, &["symbolic-ref", "--short", "HEAD"])?;
                    ensure!(
                        branch == repo.source_branch || (g.started && branch == repo.branch),
                        "checked-out branch changed since review"
                    );
                    ensure!(
                        branch == repo.branch
                            || run(
                                &path,
                                &[
                                    "show-ref",
                                    "--verify",
                                    &format!("refs/heads/{}", repo.branch)
                                ]
                            )
                            .is_err(),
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
            self.git_host.execute(&e.root, &["auth", "status"])?;
        }
        g.started = true;
        self.save_group(id, &mut g)?;
        let mut failed = false;
        for index in 0..g.repos.len() {
            let result = (|| -> Result<()> {
                let repo = &mut g.repos[index];
                let path = self.git_path(&repo.repo)?;
                match phase {
                    "commit" if repo.commit.is_empty() => {
                        // A unique trailer permits reconciliation after commit succeeded but
                        // before its result reached SQLite. Never retry a mismatched HEAD.
                        let marker = format!("Locodev-Group: {id}/{}", repo.repo);
                        let current = text(&path, &["rev-parse", "HEAD"])?;
                        if current != repo.head {
                            ensure!(
                                text(&path, &["rev-parse", "HEAD^"])? == repo.head
                                    && text(&path, &["show", "-s", "--format=%B", "HEAD"])?
                                        == format!("{}\n\n{marker}", repo.message.trim_end()),
                                "HEAD changed; manual reconciliation required"
                            );
                            ensure!(
                                text(&path, &["rev-parse", "HEAD^{tree}"])? == repo.tree,
                                "commit tree differs from reviewed selection; manual reconciliation required"
                            );
                            ensure!(
                                text(&path, &["symbolic-ref", "--short", "HEAD"])? == repo.branch,
                                "branch changed; reconcile manually"
                            );
                            repo.commit = current;
                            return Ok(());
                        }
                        ensure!(
                            review(&path, repo)? == repo.review,
                            "{} changed since review; save and review again",
                            repo.repo
                        );
                        let current_branch = text(&path, &["symbolic-ref", "--short", "HEAD"])?;
                        if current_branch != repo.branch {
                            run(&path, &["switch", "-c", &repo.branch])?;
                        }
                        if repo.files.is_empty() {
                            ensure!(
                                text(&path, &["rev-parse", "HEAD^{tree}"])? == repo.tree,
                                "commit tree differs from reviewed selection; manual reconciliation required"
                            );
                            ensure!(
                                text(&path, &["symbolic-ref", "--short", "HEAD"])? == repo.branch,
                                "branch changed; reconcile manually"
                            );
                            repo.commit = current;
                            return Ok(());
                        }
                        // Persist branch creation separately by accepting the reviewed HEAD
                        // on the target branch, without changing the reviewed tree/index.
                        let mut message = tempfile::NamedTempFile::new()?;
                        use std::io::Write;
                        write!(message, "{}\n\n{marker}\n", repo.message.trim_end())?;
                        let file = message.path().to_str().context("non-UTF8 temporary path")?;
                        let mut args = vec!["commit", "--only", "--file", file, "--"];
                        args.extend(repo.files.iter().map(String::as_str));
                        run(&path, &args)?;
                        ensure!(
                            text(&path, &["rev-parse", "HEAD^{tree}"])? == repo.tree,
                            "commit hook changed reviewed tree; reconcile manually"
                        );
                        repo.commit = text(&path, &["rev-parse", "HEAD"])?;
                    }
                    "push" if !repo.pushed => {
                        ensure!(
                            text(
                                &path,
                                &["rev-parse", &format!("refs/heads/{}", repo.branch)]
                            )? == repo.commit,
                            "local branch moved; prepare another group"
                        );
                        let target = format!("refs/heads/{}", repo.branch);
                        let remote = text(&path, &["ls-remote", "--heads", &repo.remote, &target])?;
                        if remote.split_whitespace().next() != Some(&repo.commit) {
                            run(
                                &path,
                                &[
                                    "push",
                                    "--",
                                    &repo.remote,
                                    &format!("{}:{target}", repo.commit),
                                ],
                            )?;
                        }
                        run(
                            &path,
                            &[
                                "config",
                                "--local",
                                "--replace-all",
                                &format!("branch.{}.remote", repo.branch),
                                &repo.remote,
                            ],
                        )?;
                        run(
                            &path,
                            &[
                                "config",
                                "--local",
                                "--replace-all",
                                &format!("branch.{}.merge", repo.branch),
                                &target,
                            ],
                        )?;
                        repo.pushed = true;
                    }
                    "pr" if repo.pr.is_empty() => {
                        let existing = self.git_host.execute(
                            &path,
                            &[
                                "pr",
                                "list",
                                "--repo",
                                &host_repo(&repo.origin)?,
                                "--head",
                                &repo.branch,
                                "--base",
                                &repo.base,
                                "--state",
                                "all",
                                "--json",
                                "url",
                                "--jq",
                                ".[].url",
                            ],
                        )?;
                        let urls: Vec<_> = existing.lines().filter(|s| !s.is_empty()).collect();
                        ensure!(
                            urls.len() <= 1,
                            "multiple PRs match this head/base; reconcile manually"
                        );
                        if let Some(url) = urls.first() {
                            repo.pr = (*url).into();
                        } else {
                            let body = body_file(&repo.body)?;
                            repo.pr = self.git_host.execute(
                                &path,
                                &[
                                    "pr",
                                    "create",
                                    "--repo",
                                    &host_repo(&repo.origin)?,
                                    "--head",
                                    &repo.branch,
                                    "--base",
                                    &repo.base,
                                    "--draft",
                                    "--title",
                                    &repo.title,
                                    "--body-file",
                                    body.path().to_str().context("temporary path")?,
                                ],
                            )?;
                        }
                        ensure!(
                            repo.pr.starts_with("https://") && !repo.pr.contains('\n'),
                            "unexpected PR URL; reobserve before retry"
                        );
                    }
                    "links" => {}
                    "commit" | "push" | "pr" => {}
                    _ => anyhow::bail!("unknown worker phase"),
                }
                Ok(())
            })();
            if let Err(error) = result {
                g.repos[index].error = format!("{error:#}");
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
                    let original = self.git_host.execute(
                        &path,
                        &["pr", "view", &repo.pr, "--json", "body", "--jq", ".body"],
                    )?;
                    let next = links(&original, id, &siblings)?;
                    let body = body_file(&next)?;
                    self.git_host.execute(
                        &path,
                        &[
                            "pr",
                            "edit",
                            &repo.pr,
                            "--body-file",
                            body.path().to_str().context("temporary path")?,
                        ],
                    )?;
                    repo.linked = true;
                    Ok(())
                })();
                if let Err(error) = result {
                    repo.error = format!("{error:#}");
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
