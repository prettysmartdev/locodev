//! Shared coordinated-Git policy. Frontends only author documents and render results.
use crate::*;
use lcd_engine::git::{run, text};
mod model;
pub use model::{Group, Repo};
mod mechanisms;
mod submission;
mod worker;
use mechanisms::*;
pub use mechanisms::{GitHost, SystemGitHost};
use std::collections::BTreeSet;
use submission::submission_order;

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
        let (revision, document) = self
            .git_db()?
            .git_group(&self.context.engine().key, id)?
            .context("unknown Git group; use git prepare")?;
        let mut g: Group = toml::from_str(&document)?;
        g.revision = revision;
        Ok(g)
    }
    fn save_group(&self, id: &str, g: &mut Group) -> Result<()> {
        g.revision = self.git_db()?.save_git_group(
            &self.context.engine().key,
            id,
            g.revision,
            &toml::to_string(g)?,
        )?;
        Ok(())
    }
    pub(crate) fn git_command(&self, action: &str, id: &str, input: &str) -> Result<String> {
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
                        .git_group(&self.context.engine().key, id)?
                        .is_none(),
                    "group already exists; use show/edit"
                );
                let e = self.context.engine();
                let mut g = Group {
                    revision: 0,
                    started: false,
                    phase: "draft".into(),
                    worker_error: String::new(),
                    branch: input.into(),
                    repos: vec![],
                };
                for step in lcd_plan::plan(&e.profile, &e.variant)? {
                    let path = self.git_path(&step.repo)?;
                    run(&path, &["check-ref-format", "--branch", input])?;
                    let head = text(&path, &["rev-parse", "HEAD"])?;
                    let origin = text(&path, &["remote", "get-url", "origin"])?;
                    validate_origin(&origin)?;
                    let base = text(
                        &path,
                        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
                    )
                    .unwrap_or_default()
                    .strip_prefix("origin/")
                    .unwrap_or("")
                    .to_string();
                    g.repos.push(Repo {
                        repo: step.repo,
                        path: path.clone(),
                        source_branch: text(&path, &["symbolic-ref", "--short", "HEAD"])?,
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
                let status = run(
                    &path,
                    &[
                        "status",
                        "--porcelain=v2",
                        "--branch",
                        "-z",
                        "--untracked-files=all",
                    ],
                )?;
                Ok(format!(
                    "{}\n",
                    status
                        .split(|b| *b == 0)
                        .filter(|r| !r.is_empty())
                        .map(|r| format!("{:?}", String::from_utf8_lossy(r)))
                        .collect::<Vec<_>>()
                        .join("\n")
                ))
            }
            "save" => {
                let _leases = self.context.engine().git_leases()?;
                let old = self.group(id)?;
                ensure!(
                    !old.started,
                    "group effects already started; resume or prepare a new group"
                );
                let mut next: Group = toml::from_str(input)?;
                ensure!(!next.started, "worker state cannot be edited");
                ensure!(
                    next.revision == old.revision,
                    "group changed; reopen before saving"
                );
                ensure!(
                    !next.repos.is_empty() && next.repos.len() <= 64,
                    "select 1–64 repositories"
                );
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
                    ensure!(path == before.path, "repository path changed since prepare");
                    repo.path = path.clone();
                    repo.source_branch = text(&path, &["symbolic-ref", "--short", "HEAD"])?;
                    if repo.branch.is_empty() {
                        repo.branch = next.branch.clone();
                    }
                    validate(&path, repo)?;
                    repo.origin = text(&path, &["remote", "get-url", &repo.remote])?;
                    validate_origin(&repo.origin)?;
                    ensure!(
                        text(
                            &path,
                            &["remote", "get-url", "--push", "--all", &repo.remote]
                        )? == repo.origin,
                        "multiple or distinct push URLs are unsupported; configure one reviewed destination"
                    );
                    repo.head = text(&path, &["rev-parse", "HEAD"])?;
                    repo.review = review(&path, repo)?;
                    repo.tree = selected_tree(&path, repo)?;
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
                self.process
                    .launch_git(&self.context, id, action, revision)?;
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
