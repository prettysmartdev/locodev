use super::{body_file, execute_env, run, text};
use anyhow::{Context, Result, ensure};
use std::path::Path;

/// Build standard stash commits from only the selected paths. `stash push --
/// paths` also captures unrelated index entries, which can reintroduce
/// unrelated staged content when the stash is restored later.
pub(super) fn stash_selected(root: &Path, files: &[String]) -> Result<String> {
    let review = super::worktree(root)?.review;
    let head = text(root, &["rev-parse", "HEAD"])?;
    let original_index = text(root, &["write-tree"])?;
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("index");
    let env = [(
        "GIT_INDEX_FILE",
        path.to_str().context("temporary index path")?,
    )];
    let execute = |args: &[&str]| execute_env("git", root, args, &env);
    let tree =
        || -> Result<String> { Ok(String::from_utf8(execute(&["write-tree"])?)?.trim().into()) };
    execute(&["read-tree", "HEAD"])?;
    let mut tracked = Vec::new();
    let mut untracked = Vec::new();
    for file in files {
        let in_head = !run(root, &["ls-tree", "-z", "HEAD", "--", file])?.is_empty();
        let in_index = !run(root, &["ls-tree", "-z", &original_index, "--", file])?.is_empty();
        if in_head || in_index {
            execute(&[
                "restore",
                "--source",
                &original_index,
                "--staged",
                "--",
                file,
            ])?;
        }
        if !run(root, &["ls-files", "-z", "--", file])?.is_empty() || in_head {
            tracked.push(file.as_str());
        } else {
            untracked.push(file.as_str());
        }
    }
    let index_tree = tree()?;
    if !tracked.is_empty() {
        // Start from selected index state so staged additions deleted from the
        // working tree are also represented as deletions rather than bad paths.
        let mut args = vec!["add", "--"];
        for file in &tracked {
            if root.join(file).symlink_metadata().is_ok()
                || !execute(&["ls-files", "-z", "--", file])?.is_empty()
            {
                args.push(file);
            }
        }
        if args.len() > 2 {
            execute(&args)?;
        }
    }
    let work_tree = tree()?;
    let index_commit = commit(root, &index_tree, &[&head], "locodev selected index")?;
    let mut parents = vec![head.clone(), index_commit];
    if !untracked.is_empty() {
        execute(&["read-tree", "--empty"])?;
        let mut args = vec!["add", "--"];
        args.extend(&untracked);
        execute(&args)?;
        parents.push(commit(
            root,
            &tree()?,
            &[],
            "locodev selected untracked files",
        )?);
    }
    let stash = commit(
        root,
        &work_tree,
        &parents.iter().map(String::as_str).collect::<Vec<_>>(),
        "locodev: selected working files",
    )?;
    ensure!(
        super::worktree(root)?.review == review,
        "Files changed while creating stash; no working files were removed. Refresh and try again"
    );
    run(
        root,
        &[
            "stash",
            "store",
            "--message",
            "locodev: selected working files",
            &stash,
        ],
    )?;
    let cleanup = (|| -> Result<()> {
        if !tracked.is_empty() {
            let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
            args.extend(tracked);
            run(root, &args)?;
        }
        for file in untracked {
            std::fs::remove_file(root.join(file))?;
        }
        Ok(())
    })();
    cleanup.with_context(|| {
        format!(
            "Stash {stash} was saved, but clearing selected files failed; inspect before retrying"
        )
    })?;
    Ok(format!(
        "Selected files stashed: {stash}. Restore with git stash apply --index {stash} in this repository."
    ))
}
fn commit(root: &Path, tree: &str, parents: &[&str], message: &str) -> Result<String> {
    let file = body_file(message)?;
    let mut args = vec!["commit-tree", tree];
    for parent in parents {
        args.extend(["-p", parent]);
    }
    args.extend([
        "-F",
        file.path().to_str().context("temporary message path")?,
    ]);
    text(root, &args)
}
