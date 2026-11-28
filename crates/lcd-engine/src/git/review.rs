use super::{run, text};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path};
pub fn validate_selection(path: &Path, files: &[String]) -> Result<()> {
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
    let deleted = run(
        path,
        &[
            "diff",
            "--cached",
            "--no-renames",
            "--diff-filter=D",
            "--name-only",
            "-z",
        ],
    )?;
    for file in files {
        ensure!(
            !run(path, &["ls-files", "-z", "--", file])?.is_empty()
                || deleted.split(|b| *b == 0).any(|p| p == file.as_bytes()),
            "{file:?} is untracked; stage it explicitly, then review again"
        );
    }
    let staged = run(path, &["diff", "--cached", "--name-only", "-z"])?;
    let unstaged = run(path, &["diff", "--name-only", "-z"])?;
    let mut seen = BTreeSet::new();
    for file in files {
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
pub fn review(path: &Path, files: &[String]) -> Result<String> {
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
    for file in files {
        hash.update((file.len() as u64).to_be_bytes());
        hash.update(file);
        if path.join(file).exists() {
            hash.update(run(path, &["hash-object", "--", file])?);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn selected_tree(path: &Path, files: &[String]) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("index");
    let index = index.to_str().context("temporary index path")?;
    let env = [("GIT_INDEX_FILE", index)];
    let execute = |args: &[&str]| super::execute_env("git", path, args, &env);
    execute(&["read-tree", "HEAD"])?;
    if !files.is_empty() {
        let mut args = vec!["add", "--"];
        args.extend(files.iter().map(String::as_str));
        execute(&args)?;
    }
    Ok(String::from_utf8(execute(&["write-tree"])?)?.trim().into())
}
