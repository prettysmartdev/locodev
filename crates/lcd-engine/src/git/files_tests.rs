use super::*;
use std::fs;
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    run(p, &["init", "-b", "main"]).unwrap();
    run(p, &["config", "user.name", "Fixture"]).unwrap();
    run(p, &["config", "user.email", "fixture@example.test"]).unwrap();
    for name in ["selected", "unrelated", ":(glob)*\n-odd"] {
        fs::write(p.join(name), "initial\n").unwrap();
    }
    run(p, &["add", "."]).unwrap();
    run(p, &["commit", "-m", "initial"]).unwrap();
    fs::write(p.join("selected"), "staged\n").unwrap();
    run(p, &["add", "selected"]).unwrap();
    fs::write(p.join("selected"), "unstaged\n").unwrap();
    fs::write(p.join("unrelated"), "keep staged\n").unwrap();
    run(p, &["add", "unrelated"]).unwrap();
    fs::write(p.join("new file"), "untracked\n").unwrap();
    dir
}
fn apply(p: &std::path::Path, action: &str, names: &[&str]) -> String {
    apply_files(
        p,
        action,
        &names.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        "Selected commit",
    )
    .unwrap()
}
fn unrelated_index(p: &std::path::Path) -> Vec<u8> {
    run(p, &["diff", "--cached", "--", "unrelated"]).unwrap()
}
#[test]
fn stage_unstage_and_commit_selected_whole_files_preserve_other_index_entries() {
    let dir = fixture();
    let p = dir.path();
    let unrelated = unrelated_index(p);
    apply(p, "stage", &["new file"]);
    assert_eq!(text(p, &["show", ":new file"]).unwrap(), "untracked");
    apply(p, "unstage", &["new file"]);
    assert!(p.join("new file").exists());
    assert!(
        worktree(p)
            .unwrap()
            .files
            .iter()
            .any(|f| f.path == "new file" && f.status == "Untracked")
    );
    fs::write(p.join(":(glob)*\n-odd"), "literal\n").unwrap();
    apply(p, "commit", &["selected", "new file", ":(glob)*\n-odd"]);
    assert_eq!(Repository::new(p).branch().unwrap(), "main");
    assert_eq!(text(p, &["show", "HEAD:selected"]).unwrap(), "unstaged");
    assert_eq!(text(p, &["show", "HEAD:new file"]).unwrap(), "untracked");
    assert_eq!(text(p, &["show", "HEAD:unrelated"]).unwrap(), "initial");
    assert_eq!(unrelated_index(p), unrelated);
}
#[test]
fn stash_restores_partial_staging_and_untracked_files_without_removing_other_work() {
    let dir = fixture();
    let p = dir.path();
    let unrelated = unrelated_index(p);
    let selected_index = run(p, &["diff", "--cached", "--", "selected"]).unwrap();
    let result = apply(p, "stash", &["selected", "new file"]);
    assert!(result.contains("stash apply --index"));
    assert_eq!(fs::read_to_string(p.join("selected")).unwrap(), "initial\n");
    assert!(!p.join("new file").exists());
    assert_eq!(unrelated_index(p), unrelated);
    // The stash contains only the selected paths, including its index parent.
    assert_eq!(
        text(p, &["diff", "--name-only", "stash@{0}^1", "stash@{0}^2"]).unwrap(),
        "selected"
    );
    assert_eq!(
        text(p, &["diff", "--name-only", "stash@{0}^1", "stash@{0}"]).unwrap(),
        "selected"
    );
    // Git's --index restoration requires a compatible index; preserve the
    // unrelated working copy while temporarily unstaging it for restoration.
    run(p, &["restore", "--staged", "unrelated"]).unwrap();
    run(p, &["stash", "apply", "--index"]).unwrap();
    run(p, &["add", "unrelated"]).unwrap();
    assert_eq!(
        fs::read_to_string(p.join("selected")).unwrap(),
        "unstaged\n"
    );
    assert_eq!(
        fs::read_to_string(p.join("new file")).unwrap(),
        "untracked\n"
    );
    assert_eq!(
        run(p, &["diff", "--cached", "--", "selected"]).unwrap(),
        selected_index
    );
    assert_eq!(unrelated_index(p), unrelated);
}
#[test]
fn discard_is_limited_to_confirmed_paths_including_new_files_and_symlinks() {
    let dir = fixture();
    let p = dir.path();
    let unrelated = unrelated_index(p);
    fs::write(p.join("added"), "delete me\n").unwrap();
    run(p, &["add", "added"]).unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::write(outside.path(), "outside").unwrap();
    std::os::unix::fs::symlink(outside.path(), p.join("link")).unwrap();
    apply(p, "discard", &["selected", "added", "new file", "link"]);
    assert_eq!(fs::read_to_string(p.join("selected")).unwrap(), "initial\n");
    for name in ["added", "new file", "link"] {
        assert!(p.join(name).symlink_metadata().is_err());
    }
    assert_eq!(fs::read_to_string(outside.path()).unwrap(), "outside");
    assert_eq!(unrelated_index(p), unrelated);
    assert!(apply_files(p, "discard", &["../escape".into()], "").is_err());
    assert!(apply_files(p, "discard", &[".git/config".into()], "").is_err());
}
#[test]
fn reviews_include_untracked_contents_and_branch_identity() {
    let dir = fixture();
    let p = dir.path();
    let first = worktree(p).unwrap().review;
    fs::write(p.join("new file"), "different\n").unwrap();
    let second = worktree(p).unwrap().review;
    assert_ne!(first, second);
    run(p, &["switch", "-c", "other"]).unwrap();
    assert_ne!(second, worktree(p).unwrap().review);
}
#[test]
fn failed_commit_reports_staging_and_never_commits_unrelated_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture();
    let p = dir.path();
    let before = Repository::new(p).head().unwrap();
    let hook = p.join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let error = apply_files(p, "commit", &["new file".into()], "message").unwrap_err();
    assert!(error.to_string().contains("may now be staged"));
    assert_eq!(Repository::new(p).head().unwrap(), before);
    assert_eq!(text(p, &["show", ":new file"]).unwrap(), "untracked");
}

#[test]
fn file_evidence_handles_large_binary_changes_without_capturing_a_binary_patch() {
    let dir = fixture();
    let p = dir.path();
    let data = (0..2_000_000).map(|n| (n % 251) as u8).collect::<Vec<_>>();
    fs::write(p.join("binary"), &data).unwrap();
    run(p, &["add", "binary"]).unwrap();
    let first = worktree(p).unwrap();
    assert!(first.files.iter().any(|f| f.path == "binary"));
    fs::write(p.join("binary"), vec![0; 2_000_000]).unwrap();
    assert_ne!(first.review, worktree(p).unwrap().review);
}
#[test]
fn stash_preserves_staged_additions_and_deletions() {
    let dir = fixture();
    let p = dir.path();
    run(p, &["restore", "--staged", "selected", "unrelated"]).unwrap();
    fs::write(p.join("added"), "staged new\n").unwrap();
    run(p, &["add", "added"]).unwrap();
    fs::write(p.join("added"), "working new\n").unwrap();
    run(p, &["rm", "--", ":(glob)*\n-odd"]).unwrap();
    apply(p, "stash", &["added", ":(glob)*\n-odd"]);
    assert!(!p.join("added").exists());
    assert!(p.join(":(glob)*\n-odd").exists());
    run(p, &["stash", "apply", "--index"]).unwrap();
    assert_eq!(text(p, &["show", ":added"]).unwrap(), "staged new");
    assert_eq!(
        fs::read_to_string(p.join("added")).unwrap(),
        "working new\n"
    );
    assert!(!p.join(":(glob)*\n-odd").exists());
    assert!(
        text(p, &["diff", "--cached", "--name-only", "--diff-filter=D"])
            .unwrap()
            .contains("odd")
    );
}

#[test]
fn staged_deletions_can_be_committed_and_recreated_paths_are_not_treated_as_untracked() {
    let dir = fixture();
    let p = dir.path();
    run(p, &["rm", "--", ":(glob)*\n-odd"]).unwrap();
    apply(p, "commit", &[":(glob)*\n-odd"]);
    assert!(
        run(p, &["ls-tree", "-z", "HEAD", "--", ":(glob)*\n-odd"])
            .unwrap()
            .is_empty()
    );
    run(p, &["rm", "-f", "--", "selected"]).unwrap();
    fs::write(p.join("selected"), "recreated\n").unwrap();
    let state = worktree(p).unwrap();
    assert_eq!(
        state.files.iter().filter(|f| f.path == "selected").count(),
        1
    );
    assert_ne!(
        state
            .files
            .iter()
            .find(|f| f.path == "selected")
            .unwrap()
            .status,
        "Untracked"
    );
    apply(p, "discard", &["selected"]);
    assert_eq!(fs::read_to_string(p.join("selected")).unwrap(), "initial\n");
    assert!(
        run(p, &["diff", "HEAD", "--", "selected"])
            .unwrap()
            .is_empty()
    );
}
