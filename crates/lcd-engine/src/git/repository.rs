//! Typed local Git operations. Workflow ordering and retry policy live above this adapter.
use super::*;
pub struct Repository<'a> {
    path: &'a Path,
}
impl<'a> Repository<'a> {
    pub fn new(path: &'a Path) -> Self {
        Self { path }
    }
    pub fn check_branch(&self, branch: &str) -> Result<()> {
        run(self.path, &["check-ref-format", "--branch", branch])?;
        Ok(())
    }
    pub fn head(&self) -> Result<String> {
        text(self.path, &["rev-parse", "HEAD"])
    }
    pub fn head_parent(&self) -> Result<String> {
        text(self.path, &["rev-parse", "HEAD^"])
    }
    pub fn head_tree(&self) -> Result<String> {
        text(self.path, &["rev-parse", "HEAD^{tree}"])
    }
    pub fn head_message(&self) -> Result<String> {
        text(self.path, &["show", "-s", "--format=%B", "HEAD"])
    }
    pub fn branch(&self) -> Result<String> {
        text(self.path, &["symbolic-ref", "--short", "HEAD"])
    }
    pub fn origin(&self, remote: &str) -> Result<String> {
        text(self.path, &["remote", "get-url", remote])
    }
    pub fn push_origins(&self, remote: &str) -> Result<String> {
        text(self.path, &["remote", "get-url", "--push", "--all", remote])
    }
    pub fn default_base(&self, remote: &str) -> Result<String> {
        Ok(text(
            self.path,
            &[
                "symbolic-ref",
                "--short",
                &format!("refs/remotes/{remote}/HEAD"),
            ],
        )?
        .strip_prefix(&format!("{remote}/"))
        .unwrap_or("")
        .into())
    }
    pub fn status(&self) -> Result<Vec<Vec<u8>>> {
        Ok(run(
            self.path,
            &[
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
            ],
        )?
        .split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .map(<[u8]>::to_vec)
        .collect())
    }
    pub fn branch_tip(&self, branch: &str) -> Result<Option<String>> {
        let reference = format!("refs/heads/{branch}");
        let refs = text(
            self.path,
            &[
                "for-each-ref",
                "--format=%(refname)%00%(objectname)",
                &reference,
            ],
        )?;
        Ok(refs
            .lines()
            .filter_map(|line| line.split_once('\0'))
            .find(|(name, _)| *name == reference)
            .map(|(_, oid)| oid.into()))
    }
    pub fn create_branch(&self, branch: &str) -> Result<()> {
        run(self.path, &["switch", "-c", branch])?;
        Ok(())
    }
    pub fn commit_files(&self, files: &[String], message: &str) -> Result<()> {
        let body = body_file(message)?;
        let mut args = vec![
            "commit",
            "--only",
            "--file",
            body.path().to_str().context("non-UTF8 temporary path")?,
            "--",
        ];
        args.extend(files.iter().map(String::as_str));
        run(self.path, &args)?;
        Ok(())
    }
    pub fn remote_tip(&self, remote: &str, branch: &str) -> Result<Option<String>> {
        let output = text(
            self.path,
            &[
                "ls-remote",
                "--heads",
                remote,
                &format!("refs/heads/{branch}"),
            ],
        )?;
        Ok(output.split_whitespace().next().map(str::to_owned))
    }
    pub fn push_commit(&self, remote: &str, branch: &str, commit: &str) -> Result<()> {
        run(
            self.path,
            &[
                "push",
                "--",
                remote,
                &format!("{commit}:refs/heads/{branch}"),
            ],
        )?;
        Ok(())
    }
    pub fn set_upstream(&self, remote: &str, branch: &str) -> Result<()> {
        run(
            self.path,
            &[
                "config",
                "--local",
                "--replace-all",
                &format!("branch.{branch}.remote"),
                remote,
            ],
        )?;
        run(
            self.path,
            &[
                "config",
                "--local",
                "--replace-all",
                &format!("branch.{branch}.merge"),
                &format!("refs/heads/{branch}"),
            ],
        )?;
        Ok(())
    }
}
