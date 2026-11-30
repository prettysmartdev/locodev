//! Whole-file working-tree operations. No branch switching or repository-wide resets.
use super::{Repository, run};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    os::unix::fs::PermissionsExt,
    path::{Component, Path},
};

#[derive(Clone, Debug)]
pub struct WorkingFile {
    pub path: String,
    pub status: String,
    pub blocked: bool,
}
#[derive(Clone, Debug)]
pub struct Worktree {
    pub branch: String,
    pub review: String,
    pub files: Vec<WorkingFile>,
}
fn validate_path(root: &Path, name: &str) -> Result<()> {
    let path = Path::new(name);
    ensure!(
        !name.is_empty()
            && !name.contains('\0')
            && path.components().all(|c| matches!(c, Component::Normal(_))),
        "select a relative file path"
    );
    let mut parent = root.to_path_buf();
    let parts = path.components().collect::<Vec<_>>();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        parent.push(part);
        if let Ok(meta) = parent.symlink_metadata() {
            ensure!(
                meta.is_dir() && !meta.file_type().is_symlink(),
                "file parent is not a regular directory"
            );
        }
    }
    Ok(())
}
pub fn worktree(root: &Path) -> Result<Worktree> {
    let branch = Repository::new(root)
        .branch()
        .context("Select a branch before managing files")?;
    let status = run(
        root,
        &[
            "-c",
            "status.renames=false",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
        ],
    )?;
    let mut hash = Sha256::new();
    for bytes in [
        branch.as_bytes().to_vec(),
        run(root, &["rev-parse", "HEAD"])?,
        status.clone(),
        run(
            root,
            &[
                "diff",
                "--cached",
                "--raw",
                "--no-abbrev",
                "--no-renames",
                "-z",
                "--no-ext-diff",
                "--no-textconv",
            ],
        )?,
        run(
            root,
            &[
                "diff",
                "--raw",
                "--no-abbrev",
                "--no-renames",
                "-z",
                "--no-ext-diff",
                "--no-textconv",
            ],
        )?,
    ] {
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    let mut files: Vec<WorkingFile> = Vec::new();
    for record in status.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        ensure!(record.len() > 3, "invalid Git status record");
        let name = String::from_utf8(record[3..].to_vec())
            .context("Non-UTF8 filename; manage it in Git")?;
        validate_path(root, &name)?;
        hash.update((name.len() as u64).to_be_bytes());
        hash.update(&name);
        let mut blocked =
            record[..2].contains(&b'U') || &record[..2] == b"AA" || &record[..2] == b"DD";
        match root.join(&name).symlink_metadata() {
            Ok(meta) => {
                hash.update(meta.permissions().mode().to_be_bytes());
                if meta.file_type().is_symlink() {
                    hash.update(
                        std::fs::read_link(root.join(&name))?
                            .as_os_str()
                            .as_encoded_bytes(),
                    );
                } else if meta.is_file() {
                    hash.update(run(root, &["hash-object", "--no-filters", "--", &name])?);
                } else {
                    blocked = true;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => hash.update(b"missing"),
            Err(e) => return Err(e.into()),
        }
        let status = if blocked {
            "Conflict, submodule or special file — manage in Git".into()
        } else if &record[..2] == b"??" {
            "Untracked".into()
        } else {
            format!(
                "Index: {} · Worktree: {}",
                status_label(record[0]),
                status_label(record[1])
            )
        };
        if let Some(existing) = files.iter_mut().find(|f| f.path == name) {
            existing.blocked |= blocked;
            existing.status = if existing.status == "Untracked" {
                status
            } else {
                existing.status.clone()
            };
            existing.status += " · recreated working file";
        } else {
            files.push(WorkingFile {
                path: name,
                status,
                blocked,
            });
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Worktree {
        branch,
        review: format!("{:x}", hash.finalize()),
        files,
    })
}
fn status_label(code: u8) -> &'static str {
    match code {
        b' ' => "clean",
        b'A' => "added",
        b'M' => "modified",
        b'D' => "deleted",
        b'T' => "type changed",
        _ => "changed",
    }
}
pub fn apply_files(root: &Path, action: &str, files: &[String], message: &str) -> Result<String> {
    // Block unfinished merges/rebases even when the selected path is not conflicted.
    super::validate_selection(root, &[])?;
    ensure!(
        !files.is_empty() && files.len() <= 1024,
        "select 1–1024 files"
    );
    let current = worktree(root)?;
    let mut seen = BTreeSet::new();
    for file in files {
        validate_path(root, file)?;
        ensure!(seen.insert(file), "duplicate file selection");
        ensure!(
            current.files.iter().any(|f| &f.path == file && !f.blocked),
            "{file:?} is no longer an actionable changed file; refresh first"
        );
    }
    let execute = |prefix: &[&str]| -> Result<()> {
        let mut args = prefix.to_vec();
        args.push("--");
        for file in files {
            // A deletion already staged by `git rm` has no index/worktree
            // entry for add to match. Its index state is already correct.
            if prefix != ["add"]
                || root.join(file).symlink_metadata().is_ok()
                || !run(root, &["ls-files", "-z", "--", file])?.is_empty()
            {
                args.push(file);
            }
        }
        if args.len() > prefix.len() + 1 {
            run(root, &args)?;
        }
        Ok(())
    };
    match action {
        "stage" => {
            execute(&["add"])?;
            Ok("Selected files staged. Unrelated index entries were preserved.".into())
        }
        "unstage" => {
            execute(&["restore", "--staged"])?;
            Ok("Selected files unstaged. Working copies were preserved.".into())
        }
        "commit" => {
            ensure!(!message.trim().is_empty(), "write a commit message");
            execute(&["add"])?;
            Repository::new(root).commit_files(files, message).context(
                "Commit did not finish; selected files may now be staged. Refresh before retrying",
            )?;
            Ok(format!(
                "Committed selected files on {}: {}",
                current.branch,
                Repository::new(root).head()?
            ))
        }
        "stash" => super::stash::stash_selected(root, files),
        "discard" => {
            let (untracked, tracked): (Vec<_>, Vec<_>) = files.iter().partition(|file| {
                current
                    .files
                    .iter()
                    .any(|f| &f.path == *file && f.status == "Untracked")
            });
            if !tracked.is_empty() {
                let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
                args.extend(tracked.iter().map(|f| f.as_str()));
                run(root, &args)?;
            }
            for file in untracked {
                std::fs::remove_file(root.join(file))?;
            }
            Ok("Selected changes discarded. Untracked and newly added files were deleted; unrelated files were preserved.".into())
        }
        _ => anyhow::bail!("file action must be stage, unstage, commit, stash or discard"),
    }
}
