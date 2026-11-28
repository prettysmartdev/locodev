use super::*;
use sha2::{Digest, Sha256};
pub(super) fn body_file(body: &str) -> Result<tempfile::NamedTempFile> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(body.as_bytes())?;
    Ok(file)
}

pub(super) fn validate(path: &Path, repo: &Repo) -> Result<()> {
    ensure!(
        !repo.remote.starts_with('-') && !repo.remote.is_empty(),
        "invalid remote"
    );
    run(path, &["check-ref-format", "--branch", &repo.branch])?;
    run(path, &["symbolic-ref", "HEAD"]).context("detached HEAD; select a branch manually")?;
    for state in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
    ] {
        let location = text(path, &["rev-parse", "--git-path", state])?;
        ensure!(
            !path.join(location).exists(),
            "ongoing {state}; continue/abort manually before retry"
        );
    }
    ensure!(
        run(path, &["ls-files", "-u", "-z"])?.is_empty(),
        "resolve conflicts before retry"
    );
    ensure!(
        repo.files.is_empty() || !repo.message.trim().is_empty(),
        "author a commit message"
    );
    for file in &repo.files {
        ensure!(
            !run(path, &["ls-files", "-z", "--", file])?.is_empty(),
            "{file:?} is untracked; stage it explicitly, then review again"
        );
    }
    let staged = run(path, &["diff", "--cached", "--name-only", "-z"])?;
    let unstaged = run(path, &["diff", "--name-only", "-z"])?;
    let mut seen = BTreeSet::new();
    for file in &repo.files {
        ensure!(
            !file.is_empty()
                && !file.contains('\0')
                && !Path::new(file).is_absolute()
                && Path::new(file)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
            "select relative whole-file paths"
        );
        ensure!(seen.insert(file), "duplicate selection");
        ensure!(
            !(staged.split(|b| *b == 0).any(|p| p == file.as_bytes())
                && unstaged.split(|b| *b == 0).any(|p| p == file.as_bytes())),
            "{file:?} is partially staged; reconcile it manually before selecting the whole file"
        );
        ensure!(
            !path.join(file).is_dir(),
            "select individual files, not directories"
        );
    }
    Ok(())
}
pub(super) fn review(path: &Path, repo: &Repo) -> Result<String> {
    let mut hash = Sha256::new();
    for args in [
        vec!["rev-parse", "HEAD"],
        vec!["diff", "--binary", "--no-ext-diff"],
        vec!["diff", "--cached", "--binary", "--no-ext-diff"],
        vec!["status", "--porcelain=v2", "-z", "--untracked-files=all"],
    ] {
        let bytes = run(path, &args)?;
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    for file in &repo.files {
        hash.update((file.len() as u64).to_be_bytes());
        hash.update(file);
        if path.join(file).exists() {
            hash.update(run(path, &["hash-object", "--", file])?);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub(super) fn links(body: &str, id: &str, siblings: &str) -> Result<String> {
    let start = format!("<!-- locodev:{id}:start -->");
    let end = format!("<!-- locodev:{id}:end -->");
    let section = format!("{start}\nRelated changes ({id}):\n{siblings}\n{end}");
    match (body.find(&start), body.find(&end)) {
        (None, None) => Ok(format!("{body}\n\n{section}")),
        (Some(a), Some(b)) if a < b => Ok(format!(
            "{}{}{}",
            &body[..a],
            section,
            &body[b + end.len()..]
        )),
        _ => anyhow::bail!("malformed coordination section; repair manually before retry"),
    }
}

pub(super) fn selected_tree(path: &Path, repo: &Repo) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("index");
    let index = index.to_str().context("temporary index path")?;
    let env = [("GIT_INDEX_FILE", index)];
    let execute = |args: &[&str]| lcd_engine::git::execute_env("git", path, args, &env);
    execute(&["read-tree", "HEAD"])?;
    if !repo.files.is_empty() {
        let mut args = vec!["add", "--"];
        args.extend(repo.files.iter().map(String::as_str));
        execute(&args)?;
    }
    Ok(String::from_utf8(execute(&["write-tree"])?)?.trim().into())
}

pub trait GitHost: Send + Sync {
    fn execute(&self, path: &Path, args: &[&str]) -> Result<String>;
}
pub struct SystemGitHost;
impl GitHost for SystemGitHost {
    fn execute(&self, path: &Path, args: &[&str]) -> Result<String> {
        let result = String::from_utf8(lcd_engine::git::execute("gh", path, args)?)?;
        Ok(result.strip_suffix('\n').unwrap_or(&result).into())
    }
}

pub(super) fn validate_origin(origin: &str) -> Result<()> {
    ensure!(
        !origin.starts_with('-') && !origin.contains('\n'),
        "invalid origin"
    );
    if let Some((_, rest)) = origin.split_once("://") {
        ensure!(
            !rest.split('/').next().unwrap_or("").contains('@'),
            "credential-bearing origin URLs cannot be journaled; use a credential helper or SSH alias"
        );
    }
    Ok(())
}
pub(super) fn host_repo(origin: &str) -> Result<String> {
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
