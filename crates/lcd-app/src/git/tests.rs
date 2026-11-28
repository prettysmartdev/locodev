use super::*;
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
    let app = Application::new(context, Arc::new(NoProcess), Arc::new(NoProcess));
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
}
impl GitHost for FakeHost {
    fn execute(&self, _: &Path, args: &[&str]) -> Result<String> {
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
                    format!("https://{repo}/pull/1")
                } else {
                    String::new()
                })
            }
            ["pr", "create"] => {
                assert!(args.contains(&"--draft"));
                let repo = value("--repo");
                let url = format!("https://{repo}/pull/1");
                let body = fs::read_to_string(value("--body-file"))?;
                assert_eq!(body, "Body with `code` and $dollar\n\n");
                self.created.lock().unwrap().insert(repo.into());
                self.bodies.lock().unwrap().insert(url.clone(), body);
                // Simulate remote success with a lost response for the first repo.
                if repo.ends_with("/a") {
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
