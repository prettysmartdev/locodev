use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
struct Fixture {
    dir: tempfile::TempDir,
    profile: PathBuf,
    home: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("api")).unwrap();
        let profile = dir.path().join("profile.toml");
        let home = dir.path().join("home");
        fs::write(&profile, format!(r#"schema=1
name="operation"
default_variant="dev"
root={:?}
[variants.dev]
api="dev"
[repos.api]
path="api"
test={{argv=["sh","-c","echo $$ > pid; while [ ! -f release ]; do sleep 0.02; done; echo done > completed"],timeout_secs=10}}
[repos.api.variants.dev]
command={{argv=["sleep","30"]}}
"#, dir.path())).unwrap();
        Self { dir, profile, home }
    }
    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_lcd"));
        c.args([
            "--profile",
            self.profile.to_str().unwrap(),
            "--home",
            self.home.to_str().unwrap(),
        ]);
        c
    }
    fn operation(&self) -> Option<(i64, String)> {
        let db = rusqlite::Connection::open(self.home.join("data/db.sqlite")).ok()?;
        db.query_row(
            "SELECT id,outcome FROM operations WHERE command='test' ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
    }
    fn started(&self) -> bool {
        self.dir.path().join("api/pid").exists() && self.operation().is_some()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::write(self.dir.path().join("api/release"), "release");
        if let Some((id, outcome)) = self.operation()
            && outcome == "uncertain"
        {
            let _ = self
                .command()
                .args(["cancel", &id.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}
fn until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < deadline, "fixture deadline");
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn frontend_loss_retains_worker_ownership_and_completion() {
    let f = Fixture::new();
    let mut observer = f
        .command()
        .arg("test")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until(|| f.started());
    observer.kill().unwrap();
    observer.wait().unwrap();
    let conflict = f.command().arg("up").output().unwrap();
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("busy"));
    fs::write(f.dir.path().join("api/release"), "release").unwrap();
    until(|| f.operation().is_some_and(|(_, state)| state == "completed"));
    assert!(f.dir.path().join("api/completed").exists());
}
#[test]
fn explicit_cancel_reaps_finite_work_and_releases_mutation_lease() {
    let f = Fixture::new();
    let mut observer = f
        .command()
        .arg("test")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    until(|| f.started());
    let id = f.operation().unwrap().0;
    let cancelled = f
        .command()
        .args(["cancel", &id.to_string()])
        .output()
        .unwrap();
    assert!(
        cancelled.status.success(),
        "{}",
        String::from_utf8_lossy(&cancelled.stderr)
    );
    assert!(!observer.wait().unwrap().success());
    until(|| f.operation().is_some_and(|(_, state)| state == "failed"));
    assert!(!f.dir.path().join("api/completed").exists());
    fs::write(f.dir.path().join("api/release"), "release").unwrap();
    assert!(f.command().arg("test").output().unwrap().status.success());
}
