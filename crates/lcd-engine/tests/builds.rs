use lcd_engine::Engine;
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
    let make = || {
        Engine::new(
            Profile::read(&path).unwrap(),
            temp.path().into(),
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
    let mut worker = Supervisor {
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
    wait_until(|| worker.thread.as_ref().unwrap().is_finished());
    let error = worker.thread.take().unwrap().join().unwrap().unwrap_err();
    assert!(
        error.to_string().contains("build step 1 failed"),
        "{error:#}"
    );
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
