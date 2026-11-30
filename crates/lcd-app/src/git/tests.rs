use super::*;
use lcd_engine::git::{run, text};
use std::{fs, sync::Mutex};
struct NoProcess;
impl ProcessAdapter for NoProcess {
    fn launch(&self, _: &EnvironmentContext) -> Result<()> {
        anyhow::bail!("no services in Git fixtures")
    }
}
impl BrowserAdapter for NoProcess {
    fn open(&self, _: &str) -> Result<()> {
        anyhow::bail!("no browser")
    }
}
fn fixture() -> (tempfile::TempDir, Application) {
    fixture_with_dependencies("")
}
fn fixture_with_dependencies(dependencies: &str) -> (tempfile::TempDir, Application) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in ["a", "b"] {
        let path = root.join(name);
        fs::create_dir(&path).unwrap();
        run(&path, &["init", "-b", "main"]).unwrap();
        run(&path, &["config", "user.name", "Fixture"]).unwrap();
        run(&path, &["config", "user.email", "fixture@example.test"]).unwrap();
        for file in ["selected", "unrelated", "-odd\nname"] {
            fs::write(path.join(file), "initial\n").unwrap();
        }
        run(&path, &["add", "."]).unwrap();
        run(&path, &["commit", "-m", "initial"]).unwrap();
        let origin = root.join(format!("{name}.git"));
        run(root, &["init", "--bare", origin.to_str().unwrap()]).unwrap();
        run(
            &path,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        )
        .unwrap();
        run(&path, &["push", "-u", "origin", "main"]).unwrap();
        fs::write(path.join("selected"), "changed\n").unwrap();
        fs::write(path.join("-odd\nname"), "odd changed\n").unwrap();
        fs::write(path.join("unrelated"), "staged\n").unwrap();
        run(&path, &["add", "unrelated"]).unwrap();
        fs::write(path.join("untracked"), "preserve\n").unwrap();
    }
    let profile = root.join("profile.toml");
    fs::write(
        &profile,
        format!(
            r#"schema=1
name="git"
default_variant="dev"
root={root:?}
[variants.dev]
a="dev"
b="dev"
[repos.a]
path="a"
[repos.a.variants.dev]
{dependencies}
command={{argv=["true"]}}
[repos.b]
path="b"
[repos.b.variants.dev]
command={{argv=["true"]}}
"#
        ),
    )
    .unwrap();
    let context = EnvironmentContext::resolve(&profile, root, root.join("home"), None).unwrap();
    let app = Application::new(
        context,
        Arc::new(NoProcess),
        Arc::new(NoProcess),
        Arc::new(FakeHost::default()),
    );
    (dir, app)
}
fn reviewed(app: &Application) -> Group {
    app.git_command("prepare", "change", "feature/group")
        .unwrap();
    let mut g = app.group("change").unwrap();
    for repo in &mut g.repos {
        repo.files = vec!["selected".into(), "-odd\nname".into()];
        repo.message = format!("{} commit\n\nAuthored text", repo.repo);
        repo.title = format!("{} title", repo.repo);
        repo.body = "Body with `code` and $dollar\n\n".into();
        repo.base = "main".into();
    }
    g.repos[1].branch = "feature/override".into();
    app.git_command("save", "change", &toml::to_string(&g).unwrap())
        .unwrap();
    app.group("change").unwrap()
}
#[test]
fn two_repo_commit_preserves_staging_and_partial_push_resumes() {
    let (dir, app) = fixture();
    let g = reviewed(&app);
    app.git_worker("change", "commit", g.revision).unwrap();
    let committed = app.group("change").unwrap();
    for repo in &committed.repos {
        let path = app.git_path(&repo.repo).unwrap();
        assert_eq!(
            text(&path, &["diff", "--cached", "--name-only"]).unwrap(),
            "unrelated"
        );
        assert_eq!(
            fs::read_to_string(path.join("untracked")).unwrap(),
            "preserve\n"
        );
        assert_eq!(
            text(&path, &["rev-parse", "HEAD^{tree}"]).unwrap(),
            repo.tree
        );
    }
    let hook = dir.path().join("b.git/hooks/pre-receive");
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        app.git_worker("change", "push", committed.revision)
            .is_err()
    );
    let partial = app.group("change").unwrap();
    assert!(partial.repos[0].pushed);
    assert!(!partial.repos[1].pushed);
    fs::remove_file(hook).unwrap();
    app.git_worker("change", "push", partial.revision).unwrap();
    let done = app.group("change").unwrap();
    assert!(done.repos.iter().all(|r| r.pushed));
    for (before, after) in committed.repos.iter().zip(&done.repos) {
        assert_eq!(before.commit, after.commit);
    }
}
#[test]
fn lost_commit_and_push_results_are_reobserved_without_repeating() {
    let (_dir, app) = fixture();
    let g = reviewed(&app);
    app.git_worker("change", "commit", g.revision).unwrap();
    let committed = app.group("change").unwrap();
    let mut lost = committed.clone();
    for repo in &mut lost.repos {
        repo.commit.clear();
    }
    app.save_group("change", &mut lost).unwrap();
    app.git_worker("change", "commit", lost.revision).unwrap();
    let recovered = app.group("change").unwrap();
    for (a, b) in committed.repos.iter().zip(&recovered.repos) {
        assert_eq!(a.commit, b.commit);
    }
    app.git_worker("change", "push", recovered.revision)
        .unwrap();
    let mut lost = app.group("change").unwrap();
    for repo in &mut lost.repos {
        repo.pushed = false;
    }
    app.save_group("change", &mut lost).unwrap();
    app.git_worker("change", "push", lost.revision).unwrap();
    assert!(app.group("change").unwrap().repos.iter().all(|r| r.pushed));
}
#[test]
fn changed_review_and_partial_staging_fail_before_any_mutation() {
    let (_dir, app) = fixture();
    let g = reviewed(&app);
    let b = app.git_path("b").unwrap();
    fs::write(b.join("selected"), "edited after review").unwrap();
    assert!(app.git_worker("change", "commit", g.revision).is_err());
    assert_eq!(
        text(
            &app.git_path("a").unwrap(),
            &["symbolic-ref", "--short", "HEAD"]
        )
        .unwrap(),
        "main"
    );
    run(&b, &["add", "selected"]).unwrap();
    fs::write(b.join("selected"), "partial stage").unwrap();
    assert!(
        app.git_command("save", "change", &toml::to_string(&g).unwrap())
            .is_err()
    );
}
#[derive(Default)]
struct FakeHost {
    calls: Mutex<Vec<Vec<String>>>,
    created: Mutex<BTreeSet<String>>,
    bodies: Mutex<std::collections::BTreeMap<String, String>>,
    fail_link: Mutex<bool>,
    fail_create: Mutex<Option<String>>,
    lose_response: Mutex<Option<String>>,
    pr_state: Mutex<Option<String>>,
    pr_head: Mutex<Option<String>>,
    lose_ownership: Mutex<bool>,
}
impl lcd_engine::gh::GhRunner for FakeHost {
    fn execute(&self, path: &Path, args: &[&str]) -> Result<String> {
        self.calls
            .lock()
            .unwrap()
            .push(args.iter().map(|s| (*s).into()).collect());
        let value = |flag: &str| args[args.iter().position(|s| *s == flag).unwrap() + 1];
        match &args[..2] {
            ["auth", "status"] => Ok(String::new()),
            ["pr", "list"] => {
                let repo = value("--repo");
                Ok(if self.created.lock().unwrap().contains(repo) {
                    serde_json::json!([{"url": format!("https://{repo}/pull/1"), "state": self.pr_state.lock().unwrap().as_deref().unwrap_or("OPEN"), "headRefOid": self.pr_head.lock().unwrap().clone().unwrap_or_else(|| text(path, &["rev-parse", "HEAD"]).unwrap()), "body": self.bodies.lock().unwrap().get(&format!("https://{repo}/pull/1")).cloned().unwrap_or_default()}]).to_string()
                } else {
                    "[]".into()
                })
            }
            ["pr", "create"] => {
                if *self.lose_ownership.lock().unwrap() {
                    return Err(lcd_engine::ownership::OwnershipLost::error(
                        "fixture could not confirm child cleanup",
                    ));
                }
                assert!(args.contains(&"--draft"));
                let repo = value("--repo");
                let url = format!("https://{repo}/pull/1");
                let body = fs::read_to_string(value("--body-file"))?;
                assert!(body.starts_with("Body with `code` and $dollar\n\n"));
                if self.fail_create.lock().unwrap().as_deref() == Some(repo) {
                    anyhow::bail!("creation rejected");
                }
                self.created.lock().unwrap().insert(repo.into());
                self.bodies.lock().unwrap().insert(url.clone(), body);
                // Simulate remote success with a lost response for the first repo.
                if self.lose_response.lock().unwrap().as_deref() == Some(repo) {
                    anyhow::bail!("response lost");
                }
                Ok(url)
            }
            ["pr", "view"] => Ok(self.bodies.lock().unwrap()[args[2]].clone()),
            ["pr", "edit"] => {
                if *self.fail_link.lock().unwrap() && args[2].contains("/b/") {
                    anyhow::bail!("link rejected");
                }
                self.bodies
                    .lock()
                    .unwrap()
                    .insert(args[2].into(), fs::read_to_string(value("--body-file"))?);
                Ok(String::new())
            }
            _ => anyhow::bail!("unexpected gh call"),
        }
    }
}
#[test]
fn lost_pr_response_is_discovered_and_link_failures_preserve_authored_content() {
    let (_dir, app) = fixture();
    let g = reviewed(&app);
    app.git_worker("change", "commit", g.revision).unwrap();
    let g = app.group("change").unwrap();
    app.git_worker("change", "push", g.revision).unwrap();
    let mut g = app.group("change").unwrap();
    for repo in &mut g.repos {
        repo.origin = format!("https://github.com/fixture/{}.git", repo.repo);
        run(
            &app.git_path(&repo.repo).unwrap(),
            &["remote", "set-url", "origin", &repo.origin],
        )
        .unwrap();
    }
    app.save_group("change", &mut g).unwrap();
    let host = Arc::new(FakeHost::default());
    *host.lose_response.lock().unwrap() = Some("github.com/fixture/a".into());
    let app = app.with_git_host(host.clone());
    assert!(app.git_worker("change", "pr", g.revision).is_err());
    let partial = app.group("change").unwrap();
    assert!(partial.repos[0].pr.is_empty());
    assert!(!partial.repos[1].pr.is_empty());
    app.git_worker("change", "pr", partial.revision).unwrap();
    assert_eq!(
        host.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a[1] == "create")
            .count(),
        2
    );
    *host.fail_link.lock().unwrap() = true;
    let ready = app.group("change").unwrap();
    assert!(app.git_worker("change", "links", ready.revision).is_err());
    let partial = app.group("change").unwrap();
    assert!(partial.repos[0].linked);
    assert!(!partial.repos[1].linked);
    let url = partial.repos[0].pr.clone();
    host.bodies
        .lock()
        .unwrap()
        .get_mut(&url)
        .unwrap()
        .push_str("\nExternal edit\n");
    *host.fail_link.lock().unwrap() = false;
    app.git_worker("change", "links", partial.revision).unwrap();
    let body = host.bodies.lock().unwrap()[&url].clone();
    assert!(body.starts_with("Body with `code` and $dollar\n\n"));
    assert!(body.ends_with("\nExternal edit\n"));
    assert_eq!(body.matches("<!-- locodev:change:start -->").count(), 1);
}
#[test]
fn draft_text_survives_incomplete_toml_and_reopen() {
    let (_dir, app) = fixture();
    reviewed(&app);
    let draft = "unfinished = \"";
    app.save_git_draft("change", draft).unwrap();
    assert_eq!(app.git_draft("change").unwrap(), draft);
    assert!(app.git_command("save", "change", draft).is_err());
    assert_eq!(app.git_draft("change").unwrap(), draft);
}

fn dependency_pr_fixture() -> (tempfile::TempDir, Application, Arc<FakeHost>) {
    let (dir, app) = fixture_with_dependencies("dependencies={b=\"dev\"}");
    let mut group = reviewed(&app);
    // Deliberately save A before B to prove editable order is not execution order.
    group.repos.sort_by(|a, b| a.repo.cmp(&b.repo));
    app.git_command("save", "change", &toml::to_string(&group).unwrap())
        .unwrap();
    let group = app.group("change").unwrap();
    assert_eq!(group.repos[0].repo, "a");
    app.git_worker("change", "commit", group.revision).unwrap();
    let group = app.group("change").unwrap();
    app.git_worker("change", "push", group.revision).unwrap();
    let mut group = app.group("change").unwrap();
    for repo in &mut group.repos {
        repo.origin = format!("https://github.com/fixture/{}.git", repo.repo);
        run(&repo.path, &["remote", "set-url", "origin", &repo.origin]).unwrap();
    }
    app.save_group("change", &mut group).unwrap();
    let host = Arc::new(FakeHost::default());
    (dir, app.with_git_host(host.clone()), host)
}
fn created_repos(host: &FakeHost) -> Vec<String> {
    host.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|call| call[0] == "pr" && call[1] == "create")
        .map(|call| call[call.iter().position(|s| s == "--repo").unwrap() + 1].clone())
        .collect()
}
#[test]
fn lost_worker_ownership_stays_uncertain_and_stops_group_effects() {
    let (_dir, mut app, host) = dependency_pr_fixture();
    let revision = app.group("change").unwrap().revision;
    let mut store = Store::open(&app.context.engine().home.join("data/db.sqlite")).unwrap();
    let operation = store.begin(app.context.generation(), "git").unwrap();
    app.context = Arc::new(
        Arc::try_unwrap(app.context)
            .ok()
            .unwrap()
            .with_operation(Some(operation)),
    );
    *host.lose_ownership.lock().unwrap() = true;
    let error = app.git_worker_owned("change", "pr", revision).unwrap_err();
    assert!(error.is::<lcd_engine::ownership::OwnershipLost>());
    assert_eq!(created_repos(&host), ["github.com/fixture/b"]);
    assert_eq!(
        store
            .snapshot(&app.context.engine().key)
            .unwrap()
            .operations[0]
            .outcome,
        Outcome::Uncertain
    );
    assert!(
        app.group("change").unwrap().repos[1]
            .error
            .contains("child cleanup")
    );
    let result: Result<()> = Err(anyhow::anyhow!("ownership unknown in command output"));
    assert_eq!(crate::tasks::worker_outcome(&result), Outcome::Failed);
    let panic = app.owned_task::<()>(operation, || panic!("fixture panic"));
    assert_eq!(crate::tasks::worker_outcome(&panic), Outcome::Uncertain);
}
#[test]
fn dependency_pr_is_created_first_and_linked_in_the_initial_dependent_body() {
    let (_dir, app, host) = dependency_pr_fixture();
    let group = app.group("change").unwrap();
    app.git_worker("change", "pr", group.revision).unwrap();
    assert_eq!(
        created_repos(&host),
        ["github.com/fixture/b", "github.com/fixture/a"]
    );
    let bodies = host.bodies.lock().unwrap();
    assert!(
        bodies["https://github.com/fixture/b/pull/1"]
            .starts_with("Body with `code` and $dollar\n\n")
    );
    assert!(
        bodies["https://github.com/fixture/a/pull/1"]
            .contains("- b: https://github.com/fixture/b/pull/1")
    );
    // No later edit/links action was needed to supply A's dependency URL.
    assert!(!host.calls.lock().unwrap().iter().any(|c| c[1] == "edit"));
}
#[test]
fn failed_or_uncertain_dependency_blocks_dependents_and_resumes_without_duplicates() {
    for lost_response in [false, true] {
        let (_dir, app, host) = dependency_pr_fixture();
        let fault = if lost_response {
            &host.lose_response
        } else {
            &host.fail_create
        };
        *fault.lock().unwrap() = Some("github.com/fixture/b".into());
        let group = app.group("change").unwrap();
        assert!(app.git_worker("change", "pr", group.revision).is_err());
        assert_eq!(created_repos(&host), ["github.com/fixture/b"]);
        let group = app.group("change").unwrap();
        assert!(
            group.repos[0]
                .error
                .contains("dependency b has no confirmed PR")
        );
        *fault.lock().unwrap() = None;
        app.git_worker("change", "pr", group.revision).unwrap();
        let calls = created_repos(&host);
        assert_eq!(calls.last().unwrap(), "github.com/fixture/a");
        assert_eq!(
            calls.iter().filter(|r| r.ends_with("/b")).count(),
            if lost_response { 1 } else { 2 }
        );
        assert!(
            host.bodies.lock().unwrap()["https://github.com/fixture/a/pull/1"]
                .contains("https://github.com/fixture/b/pull/1")
        );
    }
}
#[test]
fn existing_dependent_pr_gets_dependency_link_without_losing_authored_edits() {
    let (_dir, app, host) = dependency_pr_fixture();
    host.created
        .lock()
        .unwrap()
        .insert("github.com/fixture/a".into());
    host.bodies.lock().unwrap().insert(
        "https://github.com/fixture/a/pull/1".into(),
        "External authored edits\n".into(),
    );
    let group = app.group("change").unwrap();
    app.git_worker("change", "pr", group.revision).unwrap();
    let body = host.bodies.lock().unwrap()["https://github.com/fixture/a/pull/1"].clone();
    assert!(body.starts_with("External authored edits\n"));
    assert!(body.contains("https://github.com/fixture/b/pull/1"));
    let group = app.group("change").unwrap();
    app.git_worker("change", "pr", group.revision).unwrap();
    assert_eq!(
        host.bodies.lock().unwrap()["https://github.com/fixture/a/pull/1"],
        body
    );
    assert_eq!(created_repos(&host), ["github.com/fixture/b"]);
}

#[test]
fn worker_acceptance_requires_durable_phase_and_preserves_drafts_on_early_exit() {
    struct Exited;
    impl GitWorkerHandle for Exited {
        fn exited(&mut self) -> Result<Option<String>> {
            Ok(Some("exit status: 1".into()))
        }
    }
    let (_dir, app) = fixture();
    app.git_command("prepare", "acceptance", "feature/acceptance")
        .unwrap();
    let mut group = app.group("acceptance").unwrap();
    let revision = group.revision;
    assert!(
        app.await_git_acceptance("acceptance", "commit", revision, &mut Exited)
            .unwrap_err()
            .to_string()
            .contains("before acceptance")
    );
    assert_eq!(app.group("acceptance").unwrap().revision, revision);
    group.phase = "commit running".into();
    app.save_group("acceptance", &mut group).unwrap();
    // A lost worker after its durable acknowledgement remains accepted work;
    // callers must reconcile the saved group rather than silently resubmit it.
    app.await_git_acceptance("acceptance", "commit", revision, &mut Exited)
        .unwrap();
}

#[test]
fn historical_pr_is_not_adopted_and_wrong_open_head_blocks_submission() {
    for state in ["CLOSED", "MERGED", "OPEN"] {
        let (_dir, app, host) = dependency_pr_fixture();
        host.created
            .lock()
            .unwrap()
            .insert("github.com/fixture/a".into());
        *host.pr_state.lock().unwrap() = Some(state.into());
        *host.pr_head.lock().unwrap() = Some("old-commit".into());
        let group = app.group("change").unwrap();
        let result = app.git_worker("change", "pr", group.revision);
        if state == "OPEN" {
            assert!(result.is_err());
            assert!(!created_repos(&host).iter().any(|r| r.ends_with("/a")));
        } else {
            result.unwrap();
            assert!(created_repos(&host).iter().any(|r| r.ends_with("/a")));
        }
    }
}
#[test]
fn changed_generation_cannot_resume_a_reviewed_group() {
    let (dir, app) = fixture();
    let group = reviewed(&app);
    let file = dir.path().join("profile.toml");
    fs::write(
        &file,
        fs::read_to_string(&file)
            .unwrap()
            .replace("name=\"git\"", "name=\"changed\""),
    )
    .unwrap();
    let context =
        EnvironmentContext::resolve(&file, dir.path(), dir.path().join("home"), None).unwrap();
    let next = Application::new(
        context,
        Arc::new(NoProcess),
        Arc::new(NoProcess),
        Arc::new(FakeHost::default()),
    );
    assert!(
        next.git_worker("change", "commit", group.revision)
            .unwrap_err()
            .to_string()
            .contains("generation")
    );
    assert_eq!(
        text(&dir.path().join("a"), &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "main"
    );
}

#[test]
fn disjoint_git_subsets_do_not_lock_unrelated_worktrees() {
    let (_dir, app) = fixture();
    let first = app.context.engine().git_leases_for(&["a".into()]).unwrap();
    assert!(app.context.engine().git_leases_for(&["b".into()]).is_ok());
    assert!(app.context.engine().git_leases_for(&["a".into()]).is_err());
    drop(first);
}

#[test]
fn lost_response_then_closed_owned_pr_is_reconciled_without_duplicate_creation() {
    let (_dir, app, host) = dependency_pr_fixture();
    *host.lose_response.lock().unwrap() = Some("github.com/fixture/b".into());
    let g = app.group("change").unwrap();
    assert!(app.git_worker("change", "pr", g.revision).is_err());
    *host.lose_response.lock().unwrap() = None;
    *host.pr_state.lock().unwrap() = Some("CLOSED".into());
    let g = app.group("change").unwrap();
    app.git_worker("change", "pr", g.revision).unwrap();
    assert_eq!(
        created_repos(&host)
            .iter()
            .filter(|r| r.ends_with("/b"))
            .count(),
        1
    );
}

#[test]
fn staged_deletions_commit_only_reviewed_files_and_preserve_other_staging() {
    let (_dir, app) = fixture();
    for name in ["a", "b"] {
        let path = app.git_path(name).unwrap();
        run(&path, &["rm", "-f", "--", "selected", "-odd\nname"]).unwrap();
        assert!(lcd_engine::git::validate_selection(&path, &["untracked".into()]).is_err());
        assert!(lcd_engine::git::validate_selection(&path, &["missing".into()]).is_err());
    }
    let g = reviewed(&app);
    app.git_worker("change", "commit", g.revision).unwrap();
    for repo in app.group("change").unwrap().repos {
        let path = app.git_path(&repo.repo).unwrap();
        assert!(!repo.commit.is_empty());
        assert_eq!(Repository::new(&path).head_tree().unwrap(), repo.tree);
        assert_eq!(
            text(&path, &["ls-tree", "--name-only", "HEAD"]).unwrap(),
            "unrelated"
        );
        assert_eq!(
            text(&path, &["diff", "--cached", "--name-only"]).unwrap(),
            "unrelated"
        );
        assert_eq!(
            fs::read_to_string(path.join("untracked")).unwrap(),
            "preserve\n"
        );
    }
}

#[test]
fn typed_authoring_lists_changes_and_preserves_selection_and_unusual_paths() {
    let (_dir, app) = fixture();
    assert!(app.git_groups().unwrap().is_empty());
    let command = app.new_git_group("feature/forms".into());
    let Command::Git {
        action,
        group: id,
        input,
    } = command
    else {
        panic!()
    };
    app.git_command(&action, &id, &input).unwrap();
    let groups = app.git_groups().unwrap();
    assert_eq!(groups[0].0, id);
    assert_eq!(groups[0].1.branch, "feature/forms");
    let edit = app.git_edit(&id).unwrap();
    assert!(
        edit.files[0]
            .iter()
            .any(|f| f.path == "-odd\nname" && f.selectable)
    );
    assert!(
        edit.files[0]
            .iter()
            .any(|f| f.path == "untracked" && !f.selectable)
    );
    let mut draft = edit.group;
    draft.repos.remove(1);
    draft.repos[0].message = "Title\n\nMultiline body".into();
    app.save_git_draft(&id, &toml::to_string(&draft).unwrap())
        .unwrap();
    let restored = app.git_edit(&id).unwrap();
    assert_eq!(restored.included, vec![true, false]);
    assert_eq!(restored.group.repos[0].message, "Title\n\nMultiline body");
    assert_eq!(app.git_group(&id).unwrap().revision, draft.revision);
}

#[test]
fn working_file_actions_reject_stale_reviews_and_are_repository_scoped() {
    let (dir, app) = fixture();
    let snapshot = app.git_worktree("a").unwrap();
    let request = GitFileAction {
        action: "discard".into(),
        files: vec!["untracked".into()],
        review: snapshot.review,
        generation: snapshot.generation,
        message: String::new(),
    };
    fs::write(dir.path().join("a/untracked"), "new content after review").unwrap();
    assert!(
        app.apply_file_action("a", &request)
            .unwrap_err()
            .to_string()
            .contains("changed since review")
    );
    assert!(dir.path().join("a/untracked").exists());
    let mut request = request;
    request.review = app.git_worktree("a").unwrap().review;
    let b_before = run(&dir.path().join("b"), &["status", "--porcelain", "-z"]).unwrap();
    app.apply_file_action("a", &request).unwrap();
    assert!(!dir.path().join("a/untracked").exists());
    assert_eq!(
        run(&dir.path().join("b"), &["status", "--porcelain", "-z"]).unwrap(),
        b_before
    );
    assert!(app.apply_file_action("a", &request).is_err());
}
#[test]
fn file_actions_share_mutation_locks_and_generation_checks() {
    let (_dir, app) = fixture();
    let snapshot = app.git_worktree("a").unwrap();
    let mut request = GitFileAction {
        action: "stage".into(),
        files: vec!["untracked".into()],
        review: snapshot.review,
        generation: snapshot.generation,
        message: String::new(),
    };
    let lease = app.context.engine().git_leases_for(&["a".into()]).unwrap();
    assert!(app.apply_file_action("a", &request).is_err());
    drop(lease);
    request.generation = "stale".into();
    assert!(app.apply_file_action("a", &request).is_err());
}
