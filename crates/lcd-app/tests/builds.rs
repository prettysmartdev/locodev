use lcd_app::runtime::Runtime as Engine;
use lcd_profile::Profile;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

struct Supervisor {
    cancel: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<anyhow::Result<()>>>,
}
impl Drop for Supervisor {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}
fn wait_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "fixture did not reach expected state"
        );
        thread::sleep(Duration::from_millis(10));
    }
}
fn fixture() -> (tempfile::TempDir, Engine, Engine) {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("api")).unwrap();
    fs::create_dir(temp.path().join("source")).unwrap();
    fs::write(temp.path().join("api/input"), "first").unwrap();
    let profile = format!(
        r#"
schema=1
name="builds"
default_variant="dev"
root={:?}
[variants.dev]
api="dev"
[repos.api]
path="api"
[repos.api.variants.dev]
requires_present=["source"]
build=[
  {{argv=["sh","-c","test \"$(cat input)\" != fail && cp input artifact"],timeout_secs=2}},
  {{argv=["sh","-c","echo built >> builds; test -f artifact"],timeout_secs=2}}
]
command={{argv=["sh","-c","echo $$ > pid; cp artifact started; exec sleep 60"]}}
ready={{argv=["sh","-c","cmp artifact started"],timeout_secs=2}}
reload="restart"
watch=["input"]
[repos.source]
path="source"
# Even a defined prerequisite must never execute just to satisfy presence.
prerequisites=[{{argv=["/must-not-execute"]}}]
"#,
        temp.path().to_str().unwrap()
    );
    let path = temp.path().join("profile.toml");
    fs::write(&path, profile).unwrap();
    // Match EnvironmentContext::resolve: macOS temp paths may contain /var
    // aliases for /private/var, while saved environment identities are canonical.
    let path = path.canonicalize().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let make = || {
        Engine::new(
            Profile::read(&path).unwrap(),
            root.clone(),
            temp.path().join("home"),
            &path,
            "dev".into(),
        )
        .unwrap()
    };
    let engine = make();
    let client = make();
    (temp, engine, client)
}
#[test]
fn startup_and_reload_build_before_launch_and_failed_rebuild_does_not_launch() {
    let (temp, engine, client) = fixture();
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    let _worker = Supervisor {
        cancel,
        thread: Some(thread::spawn(move || engine.supervise(signal))),
    };
    wait_until(|| client.request("ready").is_ok_and(|s| s == "ready"));
    assert_eq!(
        fs::read_to_string(temp.path().join("api/started")).unwrap(),
        "first"
    );
    assert_eq!(
        fs::read_to_string(temp.path().join("api/builds")).unwrap(),
        "built\n"
    );
    assert!(!client.repo_log("source").exists());
    fs::write(temp.path().join("api/input"), "second").unwrap();
    wait_until(|| fs::read_to_string(temp.path().join("api/started")).is_ok_and(|s| s == "second"));
    assert_eq!(
        fs::read_to_string(temp.path().join("api/builds")).unwrap(),
        "built\nbuilt\n"
    );
    let pid: i32 = fs::read_to_string(temp.path().join("api/pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    fs::write(temp.path().join("api/input"), "fail").unwrap();
    wait_until(|| client.status().contains("degraded: reload failed"));
    assert_eq!(
        fs::read_to_string(temp.path().join("api/started")).unwrap(),
        "second"
    );
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert!(
        lcd_engine::logs::read(&client.repo_log("api"), None)
            .map(|p| p.text)
            .unwrap()
            .contains("build failed")
    );
    fs::write(temp.path().join("api/input"), "recovered").unwrap();
    wait_until(|| {
        fs::read_to_string(temp.path().join("api/started")).is_ok_and(|s| s == "recovered")
    });
    assert!(client.request("down").unwrap().contains("stopped"));
}
#[test]
fn missing_presence_dependency_fails_before_any_build() {
    let (temp, engine, _) = fixture();
    fs::remove_dir(temp.path().join("source")).unwrap();
    let error = engine
        .supervise(Arc::new(AtomicBool::new(false)))
        .unwrap_err();
    assert!(error.to_string().contains("presence required by api"));
    assert!(!temp.path().join("api/artifact").exists());
    assert!(!temp.path().join("api/pid").exists());
}
#[test]
fn initial_build_failure_never_launches_service() {
    let (temp, engine, _) = fixture();
    fs::write(temp.path().join("api/input"), "fail").unwrap();
    let error = engine
        .supervise(Arc::new(AtomicBool::new(false)))
        .unwrap_err();
    assert!(
        error.to_string().contains("build step 1 failed"),
        "{error:#}"
    );
    assert!(!temp.path().join("api/pid").exists());
    assert!(!temp.path().join("api/builds").exists());
}

#[test]
fn cross_repo_reload_preserves_unaffected_native_service_and_retries_dependents() {
    let (temp, mut engine, _) = fixture();
    fs::create_dir(temp.path().join("web")).unwrap();
    fs::create_dir(temp.path().join("native")).unwrap();
    fs::write(temp.path().join("source/input"), "initial").unwrap();
    let path = temp.path().join("profile.toml");
    let source = fs::read_to_string(&path)
        .unwrap()
        .replace("api=\"dev\"", "api=\"dev\"\nweb=\"dev\"\nnative=\"dev\"")
        .replace(
            "watch=[\"input\"]",
            "watch=[\"input\"]\nwatch_inputs={source=[\"input\"]}\nwatch_exclude=[\"generated\"]",
        )
        + r#"
[repos.web]
path="web"
[repos.web.variants.dev]
dependencies={api="dev"}
command={argv=["sh","-c","echo $$ > pid; echo start >> starts; exec sleep 60"]}
ready={argv=["test","-f","pid"],timeout_secs=2}
[repos.native]
path="native"
[repos.native.variants.dev]
command={argv=["sh","-c","echo $$ > pid; exec sleep 60"]}
ready={argv=["test","-f","pid"],timeout_secs=2}
reload="native"
watch=["input"]
"#;
    fs::write(&path, &source).unwrap();
    engine.profile = Profile::parse(&source).unwrap();
    let client = Engine::new(
        Profile::parse(&source).unwrap(),
        engine.root.clone(),
        engine.home.clone(),
        &engine.profile_path,
        "dev".into(),
    )
    .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    let _worker = Supervisor {
        cancel,
        thread: Some(thread::spawn(move || engine.supervise(signal))),
    };
    wait_until(|| client.request("ready").is_ok_and(|s| s == "ready"));
    let pid = |repo: &str| fs::read_to_string(temp.path().join(repo).join("pid")).unwrap();
    let native = pid("native");
    let api = pid("api");
    let web = pid("web");
    fs::write(temp.path().join("native/input"), "native owns this").unwrap();
    fs::write(temp.path().join("source/input"), "changed").unwrap();
    wait_until(|| pid("web") != web && client.request("ready").is_ok_and(|s| s == "ready"));
    assert_ne!(pid("api"), api);
    assert_eq!(pid("native"), native);
    assert!(!client.repo_log("source").exists());
    fs::write(temp.path().join("api/input"), "fail").unwrap();
    wait_until(|| client.status().contains("degraded: reload failed"));
    let view = client.view().unwrap();
    assert_eq!(
        view.repos["native"].state,
        lcd_engine::view::RepoState::Running
    );
    assert_eq!(
        view.repos["api"].state,
        lcd_engine::view::RepoState::Degraded
    );
    assert_eq!(
        view.repos["web"].state,
        lcd_engine::view::RepoState::Degraded
    );
    assert_eq!(pid("native"), native);
    let native_pid: i32 = native.trim().parse().unwrap();
    assert_eq!(unsafe { libc::kill(native_pid, 0) }, 0);
    fs::write(temp.path().join("api/input"), "fixed").unwrap();
    wait_until(|| {
        fs::read_to_string(temp.path().join("api/started")).is_ok_and(|s| s == "fixed")
            && client.request("ready").is_ok_and(|s| s == "ready")
    });
    assert_eq!(pid("native"), native);
    assert!(client.request("down").unwrap().contains("stopped"));
}

#[test]
fn edits_during_a_blocked_rebuild_are_retained_for_another_cycle() {
    let (temp, mut engine, client) = fixture();
    engine.profile.repos.get_mut("api").unwrap().variants.get_mut("dev").unwrap().build[0].argv = vec![
        "sh".into(), "-c".into(),
        "if test -f hold; then echo waiting > rebuilding; while test -f hold; do sleep 0.02; done; fi; cp input artifact".into()
    ];
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    let _worker = Supervisor {
        cancel,
        thread: Some(thread::spawn(move || engine.supervise(signal))),
    };
    wait_until(|| client.request("ready").is_ok_and(|s| s == "ready"));
    fs::write(temp.path().join("api/hold"), "").unwrap();
    fs::write(temp.path().join("api/input"), "second").unwrap();
    wait_until(|| temp.path().join("api/rebuilding").exists());
    assert!(client.status().contains("building"));
    fs::write(temp.path().join("api/input"), "third").unwrap();
    fs::remove_file(temp.path().join("api/hold")).unwrap();
    wait_until(|| {
        fs::read_to_string(temp.path().join("api/builds")).is_ok_and(|s| s.lines().count() == 3)
            && client.request("ready").is_ok_and(|s| s == "ready")
    });
    assert_eq!(
        fs::read_to_string(temp.path().join("api/started")).unwrap(),
        "third"
    );
    assert!(client.request("down").unwrap().contains("stopped"));
}

#[test]
fn reconnect_outside_workspace_uses_frozen_context_and_rejects_mislabeled_evidence() {
    let (temp, engine, client) = fixture();
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    let _worker = Supervisor {
        cancel,
        thread: Some(thread::spawn(move || engine.supervise(signal))),
    };
    wait_until(|| client.request("ready").is_ok_and(|s| s == "ready"));
    let path = temp.path().join("profile.toml");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, source.replace("name=\"builds\"", "name=\"edited\"")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let alias = outside.path().join("profile-alias.toml");
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    let connected =
        lcd_app::EnvironmentContext::connect(&alias, outside.path(), client.home.clone(), None)
            .unwrap();
    assert_eq!(connected.generation().id, client.generation());
    let desired =
        lcd_app::EnvironmentContext::resolve(&path, outside.path(), client.home.clone(), None)
            .unwrap();
    assert_ne!(desired.generation().id, client.generation());
    assert!(
        desired
            .engine()
            .evidence()
            .unwrap()
            .iter()
            .filter(|o| o.kind == lcd_store::evidence::Kind::Liveness)
            .all(|o| o.outcome == lcd_store::evidence::Outcome::Unknown)
    );
    fs::write(&path, "invalid source").unwrap();
    assert!(
        lcd_app::EnvironmentContext::connect(&path, outside.path(), client.home.clone(), None)
            .is_ok()
    );
    client.down().unwrap();
}

#[test]
fn diagnostic_words_do_not_turn_build_failure_into_lost_ownership() {
    let (temp, mut engine, _) = fixture();
    engine
        .profile
        .repos
        .get_mut("api")
        .unwrap()
        .variants
        .get_mut("dev")
        .unwrap()
        .build[0]
        .argv = vec![
        "sh".into(),
        "-c".into(),
        "echo 'exited panicked ownership unknown'; exit 1".into(),
    ];
    assert!(engine.supervise(Arc::new(AtomicBool::new(false))).is_err());
    assert!(
        fs::read_dir(temp.path().join("home/data"))
            .unwrap()
            .all(|e| e.unwrap().path().extension().is_none_or(|e| e != "owner"))
    );
}

#[test]
fn artifact_only_provider_builds_before_consumer_and_failure_blocks_launch() {
    for fail in [false, true] {
        let (temp, mut engine, client) = fixture();
        let source = engine.profile.repos.get_mut("source").unwrap();
        source.prerequisites.clear();
        source.artifacts.insert(
            "client".into(),
            vec![lcd_profile::Command {
                argv: vec![
                    "sh".into(),
                    "-c".into(),
                    if fail {
                        "exit 1"
                    } else {
                        "echo generated > output"
                    }
                    .into(),
                ],
                env: Default::default(),
                timeout_secs: 2,
            }],
        );
        let variant = engine
            .profile
            .repos
            .get_mut("api")
            .unwrap()
            .variants
            .get_mut("dev")
            .unwrap();
        variant
            .requires_build
            .insert("source".into(), "client".into());
        variant.build[0].argv = vec![
            "sh".into(),
            "-c".into(),
            "cp ../source/output artifact".into(),
        ];
        lcd_plan::validate_all(&engine.profile).unwrap();
        if fail {
            assert!(engine.supervise(Arc::new(AtomicBool::new(false))).is_err());
            assert!(!temp.path().join("api/pid").exists());
        } else {
            let cancel = Arc::new(AtomicBool::new(false));
            let signal = cancel.clone();
            let _worker = Supervisor {
                cancel,
                thread: Some(thread::spawn(move || engine.supervise(signal))),
            };
            wait_until(|| {
                fs::read_to_string(temp.path().join("api/started"))
                    .is_ok_and(|s| s == "generated\n")
            });
            assert!(!temp.path().join("source/pid").exists());
            assert!(
                client
                    .acquire_leases(&[temp.path().join("source")], false, false)
                    .is_err()
            );
        }
    }
}
