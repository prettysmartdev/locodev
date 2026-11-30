//! Shared coordinated-Git policy. Frontends only author documents and render results.
use crate::*;
pub use lcd_engine::gh::GitHost;
use lcd_engine::git::{Repository, review, selected_tree};
pub use lcd_store::groups::{Group, Repo};
mod files;
mod policy;
pub use files::{File as GitWorkingFile, GitFileAction, GitWorktree};
mod presentation;
pub use presentation::{GitEdit, GitFile};
mod submission;
mod worker;
use policy::*;
use std::collections::BTreeSet;
fn submission_order(
    profile: &lcd_profile::Profile,
    variant: &str,
    group: &Group,
) -> Result<Vec<(usize, Vec<usize>)>> {
    lcd_plan::subset_order(
        profile,
        variant,
        &group
            .repos
            .iter()
            .map(|r| r.repo.as_str())
            .collect::<Vec<_>>(),
    )
}

impl Application {
    pub fn git_draft(&self, id: &str) -> Result<String> {
        if let Some(text) = self.git_db()?.git_draft(&self.context.engine().key, id)? {
            return Ok(text);
        }
        Ok(toml::to_string_pretty(&self.group(id)?)?)
    }
    pub fn save_git_draft(&self, id: &str, text: &str) -> Result<()> {
        self.git_db()?
            .save_git_draft(&self.context.engine().key, id, Some(text))?;
        Ok(())
    }

    fn git_db(&self) -> Result<Store> {
        Ok(Store::open(
            &self.context.engine().home.join("data/db.sqlite"),
        )?)
    }
    fn git_path(&self, name: &str) -> Result<PathBuf> {
        let e = self.context.engine();
        ensure!(
            lcd_plan::plan(&e.profile, &e.variant)?
                .iter()
                .any(|s| s.repo == name),
            "repository {name} is not selected"
        );
        Ok(e.root.join(&e.profile.repos[name].path).canonicalize()?)
    }
    fn group(&self, id: &str) -> Result<Group> {
        self.git_db()?
            .load_group(&self.context.engine().key, id)?
            .context("unknown Git group; use git prepare")
    }
    fn save_group(&self, id: &str, g: &mut Group) -> Result<()> {
        Ok(self
            .git_db()?
            .save_group(&self.context.engine().key, id, g)?)
    }
    fn await_git_acceptance(
        &self,
        id: &str,
        phase: &str,
        revision: i64,
        worker: &mut dyn GitWorkerHandle,
    ) -> Result<()> {
        use std::time::{Duration, Instant};
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let state = self.group(id)?;
            if state.revision > revision && state.phase.starts_with(&format!("{phase} ")) {
                return Ok(());
            }
            if let Some(status) = worker.exited()? {
                anyhow::bail!(
                    "Git worker exited before acceptance ({status}); inspect data/git-worker.log and show the group before retry"
                );
            }
            ensure!(
                Instant::now() < deadline,
                "Git worker acceptance uncertain; show the group and inspect data/git-worker.log before retry"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    #[cfg(test)]
    pub(crate) fn git_command(&self, action: &str, id: &str, input: &str) -> Result<String> {
        self.git_command_operation(action, id, input, None)
    }
    pub(crate) fn git_command_operation(
        &self,
        action: &str,
        id: &str,
        input: &str,
        operation: Option<i64>,
    ) -> Result<String> {
        if action == "files" {
            return Ok(toml::to_string_pretty(&self.git_worktree(id)?)?);
        }
        if action == "file-action" {
            ensure!(
                input.len() <= lcd_store::groups::MAX_DOCUMENT,
                "file request exceeds 1 MiB"
            );
            let request: GitFileAction = toml::from_str(input)?;
            return self.execute_file_action(
                id,
                &request,
                operation.context("file actions require a durable operation")?,
            );
        }
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
            "group ID must contain 1–128 bytes"
        );
        match action {
            "prepare" => {
                ensure!(
                    self.git_db()?
                        .load_group(&self.context.engine().key, id)?
                        .is_none(),
                    "group already exists; use show/edit"
                );
                let e = self.context.engine();
                let mut g = Group {
                    generation: self.context.generation().id.clone(),
                    revision: 0,
                    started: false,
                    phase: "draft".into(),
                    worker_error: String::new(),
                    branch: input.into(),
                    repos: vec![],
                };
                for step in lcd_plan::plan(&e.profile, &e.variant)? {
                    let path = self.git_path(&step.repo)?;
                    let git = Repository::new(&path);
                    git.check_branch(input)?;
                    let head = git.head()?;
                    let origin = git.origin("origin")?;
                    validate_origin(&origin)?;
                    let base = git.default_base("origin").unwrap_or_default();
                    g.repos.push(Repo {
                        repo: step.repo,
                        path: path.clone(),
                        source_branch: git.branch()?,
                        branch: input.into(),
                        remote: "origin".into(),
                        base,
                        files: vec![],
                        message: String::new(),
                        title: String::new(),
                        body: String::new(),
                        review: String::new(),
                        head,
                        tree: String::new(),
                        origin,
                        commit: String::new(),
                        pushed: false,
                        pr: String::new(),
                        linked: false,
                        error: String::new(),
                    });
                }
                self.save_group(id, &mut g)?;
                Ok(toml::to_string_pretty(&g)?)
            }
            "edit" => self.git_draft(id),
            "show" => Ok(toml::to_string_pretty(&self.group(id)?)?),
            "inspect" => {
                let path = self.git_path(id)?;
                let status = Repository::new(&path).status()?;
                Ok(format!(
                    "{}\n",
                    status
                        .iter()
                        .map(|r| format!("{:?}", String::from_utf8_lossy(r)))
                        .collect::<Vec<_>>()
                        .join("\n")
                ))
            }
            "save" => {
                let old = self.group(id)?;
                ensure!(
                    !old.started,
                    "group effects already started; resume or prepare a new group"
                );
                let mut next: Group = toml::from_str(input)?;
                ensure!(
                    old.generation == self.context.generation().id
                        && next.generation == old.generation,
                    "group generation changed or legacy identity unknown; prepare a new reviewed group"
                );
                ensure!(!next.started, "worker state cannot be edited");
                ensure!(
                    next.revision == old.revision,
                    "group changed; reopen before saving"
                );
                ensure!(
                    !next.repos.is_empty() && next.repos.len() <= 64,
                    "select 1–64 repositories"
                );
                let _leases = self.context.engine().git_leases_for(
                    &next
                        .repos
                        .iter()
                        .map(|r| r.repo.clone())
                        .collect::<Vec<_>>(),
                )?;
                let mut names = BTreeSet::new();
                for repo in &mut next.repos {
                    ensure!(names.insert(repo.repo.clone()), "duplicate repo");
                    let before = old
                        .repos
                        .iter()
                        .find(|r| r.repo == repo.repo)
                        .context("repo not in prepared group")?;
                    ensure!(
                        before.commit.is_empty() && !before.pushed && before.pr.is_empty(),
                        "effects already started; resume this group or prepare a new one"
                    );
                    ensure!(
                        repo.commit.is_empty()
                            && !repo.pushed
                            && repo.pr.is_empty()
                            && !repo.linked,
                        "outcomes are worker-owned"
                    );
                    let path = self.git_path(&repo.repo)?;
                    let git = Repository::new(&path);
                    ensure!(path == before.path, "repository path changed since prepare");
                    repo.path = path.clone();
                    repo.source_branch = git.branch()?;
                    if repo.branch.is_empty() {
                        repo.branch = next.branch.clone();
                    }
                    validate(&path, repo)?;
                    repo.origin = git.origin(&repo.remote)?;
                    validate_origin(&repo.origin)?;
                    ensure!(
                        git.push_origins(&repo.remote)? == repo.origin,
                        "multiple or distinct push URLs are unsupported; configure one reviewed destination"
                    );
                    repo.head = git.head()?;
                    repo.review = review(&path, &repo.files)?;
                    repo.tree = selected_tree(&path, &repo.files)?;
                    repo.error.clear();
                }
                self.save_group(id, &mut next)?;
                self.git_db()?
                    .save_git_draft(&self.context.engine().key, id, None)?;
                Ok(format!(
                    "Reviewed whole-file selections; inspect git show {id}. Submit with revision {}.\n{}",
                    next.revision,
                    toml::to_string_pretty(&next)?
                ))
            }
            "commit" | "push" | "pr" | "links" => {
                let revision = input
                    .parse::<i64>()
                    .context("input must be the reviewed group revision")?;
                let group = self.group(id)?;
                ensure!(
                    group.revision == revision,
                    "group changed; show and review current revision"
                );
                let context = EnvironmentContext::from_snapshot(
                    &self.context.engine().profile_path,
                    self.context.engine().root.clone(),
                    self.context.engine().home.clone(),
                    self.context.engine().variant.clone(),
                    self.context.source().into(),
                )?
                .with_operation(operation);
                let mut worker = self.process.launch_git(&context, id, action, revision)?;
                self.await_git_acceptance(id, action, revision, worker.as_mut())?;
                Ok(format!(
                    "Git worker accepted {action} for {id}; git show {id} reports durable progress. Reobserve before resume.\n"
                ))
            }
            _ => anyhow::bail!(
                "Git action must be inspect, prepare, show, save, commit, push, pr or links"
            ),
        }
    }
}

#[cfg(test)]
mod tests;
