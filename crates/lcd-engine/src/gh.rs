//! Typed GitHub CLI adapter; no coordinated-group policy or persistence.
use anyhow::{Context, Result, ensure};
use std::path::Path;
pub struct PullRequestDraft<'a> {
    pub origin: &'a str,
    pub head: &'a str,
    pub base: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub draft: bool,
}
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestEvidence {
    pub url: String,
    pub state: PullRequestState,
    pub body: String,
    pub head_ref_oid: String,
}
#[derive(Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum PullRequestState {
    Open,
    Closed,
    Merged,
}
pub trait GitHost: Send + Sync {
    fn authenticate(&self, path: &Path) -> Result<()>;
    fn find_prs(
        &self,
        path: &Path,
        origin: &str,
        head: &str,
        base: &str,
    ) -> Result<Vec<PullRequestEvidence>>;
    fn create_pr(&self, path: &Path, draft: PullRequestDraft<'_>) -> Result<String>;
    fn read_body(&self, path: &Path, url: &str) -> Result<String>;
    fn update_body(&self, path: &Path, url: &str, body: &str) -> Result<()>;
}
/// The executable boundary can be faked independently of workflow policy.
pub trait GhRunner: Send + Sync {
    fn execute(&self, path: &Path, args: &[&str]) -> Result<String>;
}
pub struct SystemGitHost;
impl GhRunner for SystemGitHost {
    fn execute(&self, path: &Path, args: &[&str]) -> Result<String> {
        let result = String::from_utf8(crate::git::execute("gh", path, args)?)?;
        Ok(result.strip_suffix('\n').unwrap_or(&result).into())
    }
}
impl<T: GhRunner> GitHost for T {
    fn authenticate(&self, path: &Path) -> Result<()> {
        self.execute(path, &["auth", "status"])?;
        Ok(())
    }
    fn find_prs(
        &self,
        path: &Path,
        origin: &str,
        head: &str,
        base: &str,
    ) -> Result<Vec<PullRequestEvidence>> {
        Ok(serde_json::from_str(&self.execute(
            path,
            &[
                "pr",
                "list",
                "--repo",
                &host_repo(origin)?,
                "--head",
                head,
                "--base",
                base,
                "--state",
                "all",
                "--json",
                "url,state,headRefOid,body",
            ],
        )?)?)
    }
    fn create_pr(&self, path: &Path, draft: PullRequestDraft<'_>) -> Result<String> {
        let body = crate::git::body_file(draft.body)?;
        let repo = host_repo(draft.origin)?;
        let mut args = vec![
            "pr",
            "create",
            "--repo",
            &repo,
            "--head",
            draft.head,
            "--base",
            draft.base,
            "--title",
            draft.title,
            "--body-file",
            body.path().to_str().context("temporary path")?,
        ];
        if draft.draft {
            args.push("--draft");
        }
        self.execute(path, &args)
    }
    fn read_body(&self, path: &Path, url: &str) -> Result<String> {
        self.execute(
            path,
            &["pr", "view", url, "--json", "body", "--jq", ".body"],
        )
    }
    fn update_body(&self, path: &Path, url: &str, body: &str) -> Result<()> {
        let body = crate::git::body_file(body)?;
        self.execute(
            path,
            &[
                "pr",
                "edit",
                url,
                "--body-file",
                body.path().to_str().context("temporary path")?,
            ],
        )?;
        Ok(())
    }
}
fn host_repo(origin: &str) -> Result<String> {
    let value = if let Some(rest) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    {
        rest.to_owned()
    } else if let Some(rest) = origin.strip_prefix("git@") {
        rest.replacen(':', "/", 1)
    } else {
        anyhow::bail!(
            "PRs need an HTTPS or git@host:owner/repo origin; local Git operations remain available"
        )
    };
    let value = value.trim_end_matches(".git");
    ensure!(
        value.split('/').count() == 3,
        "origin must identify host/owner/repository"
    );
    Ok(value.into())
}
