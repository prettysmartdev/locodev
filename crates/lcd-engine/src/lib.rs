//! Unix supervisor, bounded commands, and durable operation history.
#![cfg(unix)]
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use lcd_plan::{Step, plan, presence_requirements};
use lcd_profile::{Command, Profile, Reload};
use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub struct Engine {
    pub profile: Profile,
    pub root: PathBuf,
    pub home: PathBuf,
    pub key: String,
    pub variant: String,
}
impl Engine {
    pub fn new(
        profile: Profile,
        root: PathBuf,
        home: PathBuf,
        profile_path: &Path,
        variant: String,
    ) -> Result<Self> {
        fs::create_dir_all(home.join("data"))?;
        // Stable FNV-1a identity, independent of Rust's randomized hashers.
        let identity = format!(
            "{}\0{}",
            profile_path.canonicalize()?.display(),
            root.display()
        );
        let hash = identity.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
        Ok(Self {
            profile,
            root,
            home,
            key: format!("{hash:016x}"),
            variant,
        })
    }
    pub fn socket(&self) -> PathBuf {
        self.home.join("data").join(format!("{}.sock", self.key))
    }
    pub fn log(&self) -> PathBuf {
        self.home.join("data").join(format!("{}.log", self.key))
    }
    pub fn repo_log(&self, repo: &str) -> PathBuf {
        let id = self
            .profile
            .repos
            .keys()
            .position(|name| name == repo)
            .unwrap_or(0);
        self.home
            .join("data")
            .join(format!("{}-repo-{id}.log", self.key))
    }
    fn database(&self) -> Result<Connection> {
        let db = Connection::open(self.home.join("data/db.sqlite"))?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY, environment TEXT NOT NULL, repo TEXT NOT NULL, state TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);")?;
        Ok(db)
    }
    fn record(&self, repo: &str, state: &str) -> Result<()> {
        self.database()?.execute(
            "INSERT INTO events(environment,repo,state) VALUES (?1,?2,?3)",
            params![self.key, repo, state],
        )?;
        Ok(())
    }
    pub fn request(&self, request: &str) -> Result<String> {
        let mut stream = UnixStream::connect(self.socket()).context(
            "environment supervisor unavailable; run lcd up (inspect logs if startup failed)",
        )?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        stream.write_all(request.as_bytes())?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        Ok(response)
    }
    pub fn status(&self) -> String {
        self.request("status").unwrap_or_else(|_| "Environment stopped or supervisor unreachable. Run lcd up; inspect lcd logs for failures.\n".into())
    }
    pub fn check_paths(&self) -> Result<()> {
        for (name, users) in presence_requirements(&self.profile, &self.variant)? {
            let path = self.root.join(&self.profile.repos[&name].path);
            ensure!(
                path.is_dir(),
                "{name}: required repository missing at {} (presence required by {}); clone it there or correct the profile path",
                path.display(),
                users.join(", ")
            );
        }
        for step in plan(&self.profile, &self.variant)? {
            let name = &step.repo;
            let repo = &self.profile.repos[name];
            ensure!(
                self.root.join(&repo.path).is_dir(),
                "{name}: repository missing at {}; clone it there or correct the profile path",
                self.root.join(&repo.path).display()
            );
        }
        Ok(())
    }
    pub fn action(&self, action: &str, mut progress: impl FnMut(String)) -> Result<()> {
        self.check_paths()?;
        let steps = plan(&self.profile, &self.variant)?;
        // Preflight the entire operation before making changes.
        if action == "pull" || action == "test" {
            for step in &steps {
                let repo = &self.profile.repos[&step.repo];
                ensure!(
                    if action == "pull" {
                        repo.pull.is_some()
                    } else {
                        repo.test.is_some()
                    },
                    "{}: no {action} command defined; add repos.{}.{action}",
                    step.repo,
                    step.repo
                );
            }
        }
        // One mutating operation per environment; checks may run beside services.
        let _lock = if action == "pull" || action == "test" {
            Some(self.lock()?)
        } else {
            None
        };
        for step in steps {
            let repo = &self.profile.repos[&step.repo];
            let commands: Vec<&Command> = match action {
                "doctor" => repo.prerequisites.iter().collect(),
                "probe" => repo.probe.iter().collect(),
                "pull" => repo.pull.iter().collect(),
                "test" => repo.test.iter().collect(),
                _ => bail!("unknown action {action}"),
            };
            for command in commands {
                progress(format!("{}: {action} …", step.repo));
                let output = run(command, &self.root.join(&repo.path)).with_context(|| {
                    format!(
                        "{}: {action} failed; fix the command or prerequisite and retry",
                        step.repo
                    )
                })?;
                if !output.trim().is_empty() {
                    progress(output);
                }
            }
            progress(format!("{}: {action} complete", step.repo));
        }
        Ok(())
    }
    fn lock(&self) -> Result<File> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.home.join("data").join(format!("{}.lock", self.key)))?;
        file.try_lock_exclusive().context(
            "environment is busy or running; use lcd down before pull/test or another up",
        )?;
        Ok(file)
    }
    pub fn supervise(&self, cancelled: Arc<AtomicBool>) -> Result<()> {
        let _lock = self.lock()?;
        self.check_paths()?;
        let steps = plan(&self.profile, &self.variant)?;
        self.action("doctor", |line| println!("{line}"))?;
        let _ = fs::remove_file(self.socket());
        let listener = UnixListener::bind(self.socket())
            .context("cannot bind supervisor socket (profile home path may be too long)")?;
        listener.set_nonblocking(true)?;
        let _socket_guard = SocketGuard(self.socket());
        let mut running = Running::default();
        // Capture before builds/startup so source edits during them are not swallowed.
        let mut fingerprint = self.fingerprint()?;
        self.start(&steps, &mut running, &cancelled)?;
        let mut last_watch = Instant::now();
        while !cancelled.load(Ordering::Relaxed) {
            if let Ok((mut stream, _)) = listener.accept() {
                stream.set_read_timeout(Some(Duration::from_secs(1)))?;
                let mut request = String::new();
                if (&mut stream).take(64).read_to_string(&mut request).is_ok() {
                    let response = match request.as_str() {
                        "status" => steps
                            .iter()
                            .map(|s| format!("{}:{}  running\n", s.repo, s.variant))
                            .collect::<String>(),
                        "down" => {
                            running.stop();
                            self.record("*", "stopped")?;
                            drop(_socket_guard);
                            drop(listener);
                            drop(_lock);
                            stream.write_all(b"Environment stopped\n")?;
                            return Ok(());
                        }
                        _ => "Unknown supervisor request\n".into(),
                    };
                    let _ = stream.write_all(response.as_bytes());
                }
            }
            for (name, child) in &mut running.children {
                if let Some(status) = child.try_wait()? {
                    self.record(name, "exited")?;
                    bail!(
                        "{name} exited unexpectedly ({status}); environment stopped; inspect lcd logs and retry lcd up"
                    );
                }
            }
            if last_watch.elapsed() >= Duration::from_millis(500) {
                let next = self.fingerprint()?;
                if fingerprint != next {
                    // Restart the full graph so dependents never retain stale connections.
                    running.stop();
                    self.start(&steps, &mut running, &cancelled)?;
                    fingerprint = next;
                }
                last_watch = Instant::now();
            }
            thread::sleep(Duration::from_millis(50));
        }
        running.stop();
        self.record("*", "stopped")?;
        Ok(())
    }
    fn start(&self, steps: &[Step], running: &mut Running, cancelled: &AtomicBool) -> Result<()> {
        self.check_paths()?;
        for step in steps {
            ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
            let repo = &self.profile.repos[&step.repo];
            let variant = &repo.variants[&step.variant];
            let cwd = self.root.join(&repo.path);
            let mut log = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.repo_log(&step.repo))?;
            for (index, build) in variant.build.iter().enumerate() {
                ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
                self.record(&step.repo, "building")?;
                writeln!(log, "[lcd] build step {}", index + 1)?;
                match run(build, &cwd) {
                    Ok(output) => writeln!(log, "{output}")?,
                    Err(error) => {
                        writeln!(log, "[lcd] build failed: {error:#}")?;
                        self.record(&step.repo, "build_failed")?;
                        return Err(error).with_context(|| format!("{}:{}: build step {} failed; fix the build and retry lcd up (see lcd logs {})", step.repo, step.variant, index + 1, step.repo));
                    }
                }
            }
            ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
            let mut process = process(&variant.command, &cwd);
            process.stdout(log.try_clone()?).stderr(log);
            let child = process.spawn().with_context(|| {
                format!("{}: cannot launch {:?}", step.repo, variant.command.argv)
            })?;
            running.children.push((step.repo.clone(), child));
            if let Some(check) = &variant.ready {
                // A readiness probe is bounded; nonzero exit means startup failed.
                let deadline = Instant::now() + Duration::from_secs(check.timeout_secs);
                loop {
                    ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
                    let mut attempt = check.clone();
                    attempt.timeout_secs = deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs()
                        .max(1);
                    match run(&attempt,&cwd) {
                        Ok(_) => break,
                        Err(error) if Instant::now()>=deadline => return Err(error).with_context(|| format!("{}: readiness deadline exceeded; inspect repo logs and readiness command",step.repo)),
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                    for (name, child) in &mut running.children {
                        ensure!(
                            child.try_wait()?.is_none(),
                            "{name} exited before readiness; inspect lcd logs"
                        );
                    }
                }
            }
            for (name, child) in &mut running.children {
                ensure!(
                    child.try_wait()?.is_none(),
                    "{name} exited during startup; inspect lcd logs"
                );
            }
            self.record(&step.repo, "running")?;
        }
        Ok(())
    }
    fn fingerprint(&self) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let mut files = BTreeMap::new();
        for step in plan(&self.profile, &self.variant)? {
            let repo = &self.profile.repos[&step.repo];
            let variant = &repo.variants[&step.variant];
            if variant.reload == Reload::Restart {
                for path in &variant.watch {
                    snapshot(&self.root.join(&repo.path).join(path), &mut files)?;
                }
            }
        }
        Ok(files)
    }
}
fn snapshot(path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            snapshot(&entry?.path(), files)?;
        }
    } else {
        files.insert(path.into(), fs::read(path)?);
    }
    Ok(())
}
fn process(command: &Command, cwd: &Path) -> Process {
    let mut process = Process::new(&command.argv[0]);
    process
        .args(&command.argv[1..])
        .envs(&command.env)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .process_group(0);
    process
}
/// Capture command output to a temporary file, avoiding pipe deadlocks on large output.
pub fn run(command: &Command, cwd: &Path) -> Result<String> {
    let mut process = process(command, cwd);
    // Anonymous files avoid exposing output and clean up automatically.
    let output = tempfile::tempfile()?;
    process
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?);
    let child = process
        .spawn()
        .with_context(|| format!("cannot execute {:?} in {}", command.argv, cwd.display()))?;
    let mut running = Running {
        children: vec![("command".into(), child)],
    };
    let deadline = Instant::now() + Duration::from_secs(command.timeout_secs);
    let status = loop {
        if let Some(status) = running.children[0].1.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            bail!(
                "command {:?} timed out after {}s",
                command.argv,
                command.timeout_secs
            );
        }
        thread::sleep(Duration::from_millis(20));
    };
    use std::io::{Seek, SeekFrom};
    let mut output = output;
    output.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    output.take(1024 * 1024).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    ensure!(
        status.success(),
        "command {:?} failed ({status}):\n{text}",
        command.argv
    );
    Ok(text)
}
#[derive(Default)]
struct Running {
    children: Vec<(String, Child)>,
}
impl Running {
    fn stop(&mut self) {
        for (_, child) in self.children.iter_mut().rev() {
            // The supervisor created each process group and retains its Child handle.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGTERM);
            }
        }
        if !self.children.is_empty() {
            thread::sleep(Duration::from_millis(200));
        }
        for (_, child) in self.children.iter_mut().rev() {
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.wait();
        }
        self.children.clear();
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}
struct SocketGuard(PathBuf);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
