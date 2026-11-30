//! Reviewed, repository-scoped working-file commands shared by CLI and TUI.
use super::*;
pub use lcd_engine::git::WorkingFile;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitFileAction {
    pub action: String,
    pub files: Vec<String>,
    pub review: String,
    pub generation: String,
    #[serde(default)]
    pub message: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct GitWorktree {
    pub repo: String,
    pub branch: String,
    pub review: String,
    pub generation: String,
    pub files: Vec<File>,
}
#[derive(Clone, Debug, Serialize)]
pub struct File {
    pub path: String,
    pub status: String,
    pub blocked: bool,
}
impl Application {
    pub fn git_worktree(&self, repo: &str) -> Result<GitWorktree> {
        let tree = lcd_engine::git::worktree(&self.git_path(repo)?)?;
        Ok(GitWorktree {
            repo: repo.into(),
            branch: tree.branch,
            review: tree.review,
            generation: self.context.generation().id.clone(),
            files: tree
                .files
                .into_iter()
                .map(
                    |WorkingFile {
                         path,
                         status,
                         blocked,
                     }| File {
                        path,
                        status,
                        blocked,
                    },
                )
                .collect(),
        })
    }
    pub(super) fn apply_file_action(&self, repo: &str, request: &GitFileAction) -> Result<String> {
        ensure!(
            request.generation == self.context.generation().id,
            "Profile changed; refresh working files"
        );
        ensure!(
            ["stage", "unstage", "stash", "discard", "commit"].contains(&request.action.as_str()),
            "Unknown file action"
        );
        let e = self.context.engine();
        let leases = e.git_leases_for(&[repo.to_owned()])?;
        leases.protect_children()?;
        let path = self.git_path(repo)?;
        let current = lcd_engine::git::worktree(&path)?;
        ensure!(
            current.review == request.review,
            "Repository changed since review; refresh files and confirm again. No changes were made."
        );
        lcd_engine::git::apply_files(&path, &request.action, &request.files, &request.message)
    }
    pub fn git_files_worker(&self, repo: &str, input: &str, operation: i64) -> Result<()> {
        let request: GitFileAction = toml::from_str(input)?;
        let e = self.context.engine();
        let result = self.owned_task(operation, || self.apply_file_action(repo, &request));
        let detail = match &result {
            Ok(text) => text.clone(),
            Err(error) => format!(
                "{error:#}. Inspect working files before retrying; earlier steps may have completed."
            ),
        };
        e.record(repo, &format!("operation {operation}: {detail}"))?;
        Store::open(&e.home.join("data/db.sqlite"))?.finish(
            &e.key,
            operation,
            crate::tasks::worker_outcome(&result),
        )?;
        result.map(|_| ())
    }
    pub(super) fn execute_file_action(
        &self,
        repo: &str,
        request: &GitFileAction,
        operation: i64,
    ) -> Result<String> {
        use std::{thread, time::Duration};
        let mut child = self.process.launch_git_files(
            &self.context,
            repo,
            &toml::to_string(request)?,
            operation,
        )?;
        loop {
            let state = self.snapshot()?;
            let op = state
                .operations
                .iter()
                .find(|o| o.id == operation)
                .context("File operation disappeared; inspect history")?;
            if op.outcome != Outcome::Uncertain {
                let detail = state
                    .observations
                    .iter()
                    .find_map(|o| o.state.strip_prefix(&format!("operation {operation}: ")))
                    .unwrap_or("Inspect working files and operation history.");
                ensure!(op.outcome == Outcome::Completed, "{detail}");
                return Ok(detail.into());
            }
            if let Some(status) = child.exited()? {
                anyhow::bail!(
                    "File worker exited ({status}); inspect working files and operation #{operation} before retrying"
                );
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}
