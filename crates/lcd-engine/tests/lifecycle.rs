use lcd_engine::{Engine, run};
use lcd_profile::{Command, Profile};
use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

fn fixture(extra: &str) -> (tempfile::TempDir, Engine) {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("api")).unwrap();
    let source = format!(
        r#"
schema=1
name="fixture"
default_variant="dev"
root={root:?}
[variants.dev]
api="dev"
{extra}
[repos.api]
path="api"
[repos.api.variants.dev]
command={{argv=["sh","-c","echo $$ > service.pid; echo hello; exec sleep 60"]}}
ready={{argv=["sh","-c","test -f service.pid"],timeout_secs=2}}
"#,
        root = temp.path().to_str().unwrap()
    );
    let path = temp.path().join("fixture.toml");
    fs::write(&path, &source).unwrap();
    let profile = Profile::parse(&source).unwrap();
    let engine = Engine::new(
        profile,
        temp.path().into(),
        temp.path().join("home"),
        &path,
        "dev".into(),
    )
    .unwrap();
    (temp, engine)
}
fn assert_stopped(temp: &tempfile::TempDir) {
    let pid: i32 = fs::read_to_string(temp.path().join("api/service.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        -1,
        "owned process survived shutdown"
    );
}
#[test]
fn background_lifecycle_logs_lock_and_state() {
    let (temp, engine) = fixture("");
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let path = temp.path().join("fixture.toml");
    let client = Engine::new(
        Profile::read(&path).unwrap(),
        temp.path().into(),
        temp.path().join("home"),
        &path,
        "dev".into(),
    )
    .unwrap();
    let worker = thread::spawn(move || engine.supervise(cancel));
    let deadline = Instant::now() + Duration::from_secs(5);
    while client.request("status").is_err() {
        if Instant::now() > deadline {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let result = worker.join();
            panic!("startup failed: {result:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(client.status().contains("api:dev  running"));
    assert!(
        lcd_engine::logs::read(&client.repo_log("api"), None)
            .map(|p| p.text)
            .unwrap()
            .contains("hello")
    );
    assert!(
        client
            .supervise(Arc::new(AtomicBool::new(false)))
            .unwrap_err()
            .to_string()
            .contains("busy")
    );
    assert!(client.request("down").unwrap().contains("stopped"));
    // The down acknowledgement must mean ownership is already released.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(
            client
                .home
                .join("data")
                .join(format!("{}.lock", client.key)),
        )
        .unwrap();
    fs2::FileExt::try_lock_exclusive(&lock).expect("down acknowledged before releasing ownership");
    drop(lock);
    worker.join().unwrap().unwrap();
    assert_stopped(&temp);
    assert!(!client.socket().exists());
    let db = rusqlite::Connection::open(temp.path().join("home/data/db.sqlite")).unwrap();
    let state: String = db
        .query_row(
            "SELECT state FROM events ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(state, "stopped");
}
#[test]
fn failed_launch_rolls_back_preceding_service() {
    let (temp, mut engine) = fixture("");
    let source = fs::read_to_string(temp.path().join("fixture.toml"))
        .unwrap()
        .replace("api=\"dev\"", "api=\"dev\"\nweb=\"dev\"")
        + r#"
[repos.web]
path="web"
[repos.web.variants.dev]
command={argv=["/nonexistent/lcd-test-executable"]}
dependencies={api="dev"}
"#;
    fs::create_dir(temp.path().join("web")).unwrap();
    engine.profile = Profile::parse(&source).unwrap();
    assert!(
        engine
            .supervise(Arc::new(AtomicBool::new(false)))
            .unwrap_err()
            .to_string()
            .contains("web")
    );
    assert_stopped(&temp);
    assert!(!engine.socket().exists());
}
#[test]
fn commands_capture_failures_and_bound_execution() {
    let temp = tempfile::tempdir().unwrap();
    let command = |args: &[&str]| Command {
        argv: args.iter().map(|s| s.to_string()).collect(),
        env: BTreeMap::new(),
        timeout_secs: 1,
    };
    let error = run(
        &command(&["sh", "-c", "echo actionable >&2; exit 7"]),
        temp.path(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("actionable"));
    assert!(
        run(&command(&["sleep", "60"]), temp.path())
            .unwrap_err()
            .to_string()
            .contains("timed out")
    );
}

#[test]
fn storage_failure_during_down_still_cleans_owned_processes_without_success_ack() {
    let (temp, engine) = fixture("");
    let path = temp.path().join("fixture.toml");
    let client = Engine::new(
        Profile::read(&path).unwrap(),
        temp.path().into(),
        temp.path().join("home"),
        &path,
        "dev".into(),
    )
    .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = cancel.clone();
    let worker = thread::spawn(move || engine.supervise(signal));
    let deadline = Instant::now() + Duration::from_secs(5);
    while client.request("status").is_err() {
        if Instant::now() > deadline {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            let result = worker.join();
            panic!("fixture failed: {result:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let db = rusqlite::Connection::open(client.home.join("data/db.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'injected storage failure');END;").unwrap();
    let result = client.request("down");
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    worker.join().unwrap().unwrap();
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("owned services stopped")
    );
    assert_stopped(&temp);
    assert!(!client.socket().exists());
}

#[test]
fn failed_readiness_evidence_does_not_stop_or_relabel_a_live_service() {
    use lcd_engine::observations::{Kind, Outcome};
    let (temp, engine) = fixture("");
    let path = temp.path().join("fixture.toml");
    let client = Engine::new(
        Profile::read(&path).unwrap(),
        temp.path().into(),
        temp.path().join("home"),
        &path,
        "dev".into(),
    )
    .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    // A guard cancels and joins even when an assertion fails.
    struct Guard(
        Arc<AtomicBool>,
        Option<thread::JoinHandle<anyhow::Result<()>>>,
    );
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(t) = self.1.take() {
                let _ = t.join();
            }
        }
    }
    let signal = cancel.clone();
    let _guard = Guard(
        cancel,
        Some(thread::spawn(move || engine.supervise(signal))),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while client.request("status").is_err() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    fs::remove_file(temp.path().join("api/service.pid")).unwrap();
    assert!(client.probe(false, |_| {}).is_err());
    let evidence = client.evidence().unwrap();
    assert!(
        evidence
            .iter()
            .any(|o| o.kind == Kind::Readiness && o.outcome == Outcome::Failure)
    );
    assert!(
        evidence
            .iter()
            .any(|o| o.kind == Kind::Liveness && o.outcome == Outcome::Success)
    );
    assert_eq!(client.variant, "dev");
    assert!(client.request("down").unwrap().contains("stopped"));
}
