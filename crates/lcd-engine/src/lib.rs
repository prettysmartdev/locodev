//! Unix supervisor, bounded commands, and durable operation history.
#![cfg(unix)]
pub mod logs;
pub mod observations;
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use lcd_plan::{Step, plan, presence_requirements};
use lcd_profile::{Command, Profile, Reload};
use lcd_store::Store;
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
        Arc, Mutex,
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
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(home.join("data"), fs::Permissions::from_mode(0o700))?;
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
        self.home
            .join("data")
            .join(format!("{}-{}.logs", self.key, self.generation()))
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
            .join(format!("{}-{}-repo-{id}.logs", self.key, self.generation()))
    }
    pub fn generation(&self) -> String {
        let hash = format!("{}\0{:?}\0{}", self.key, self.profile, self.variant)
            .bytes()
            .fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            });
        format!("{hash:016x}")
    }
    fn record(&self, repo: &str, state: &str) -> Result<()> {
        Store::open(&self.home.join("data/db.sqlite"))?.observe(&self.key, repo, state)?;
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
        ensure!(
            !response.is_empty(),
            "supervisor closed without acknowledging the request; outcome uncertain, inspect lcd logs"
        );
        ensure!(!response.starts_with("ERROR:"), "{response}");
        Ok(response)
    }
    pub fn status(&self) -> String {
        self.request("status").unwrap_or_else(|_| "Environment state unknown: supervisor unavailable. Inspect lcd logs before starting services.\n".into())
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
        if action == "doctor" || action == "probe" {
            return self.probe(action == "doctor", progress);
        }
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
        let mut supervisor_log = logs::Writer::new(&self.log())?;
        let mut log_error = None;
        self.action("doctor", |line| {
            if let Err(e) = supervisor_log.append(line.as_bytes()) {
                log_error = Some(e);
            }
        })?;
        if let Some(e) = log_error {
            return Err(e);
        }
        let _ = fs::remove_file(self.socket());
        let listener = UnixListener::bind(self.socket())
            .context("cannot bind supervisor socket (profile home path may be too long)")?;
        listener.set_nonblocking(true)?;
        let _socket_guard = SocketGuard(self.socket());
        let mut running = Running::default();
        let capture_error = Arc::new(Mutex::new(None));
        // Capture before builds/startup so source edits during them are not swallowed.
        let mut fingerprint = self.fingerprint()?;
        self.start(&steps, &mut running, &cancelled, &capture_error)?;
        let mut last_watch = Instant::now();
        while !cancelled.load(Ordering::Relaxed) {
            if let Ok((mut stream, _)) = listener.accept() {
                stream.set_read_timeout(Some(Duration::from_secs(1)))?;
                let mut request = String::new();
                if (&mut stream).take(64).read_to_string(&mut request).is_ok() {
                    let response = match request.as_str() {
                        "status" => steps
                            .iter()
                            .map(|s| format!("{}:{}  running; readiness {}{}\n", s.repo, s.variant,
                                if self.profile.repos[&s.repo].variants[&s.variant].ready.is_some() { "startup check passed (historical; retry lcd probe for current evidence)" } else { "unknown (no readiness check)" },
                                capture_error.lock().unwrap().as_ref().map_or(String::new(), |e|format!("; {e}"))))
                            .collect::<String>(),
                        "down" => {
                            running.stop();
                            let recorded = self.record("*", "stopped");
                            drop(_socket_guard);
                            drop(listener);
                            drop(_lock);
                            match recorded {
                                Ok(()) => stream.write_all(b"Environment stopped\n")?,
                                Err(error) => stream.write_all(format!("ERROR: owned services stopped but observation could not be saved: {error:#}\n").as_bytes())?,
                            }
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
                    self.start(&steps, &mut running, &cancelled, &capture_error)?;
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
    fn start(
        &self,
        steps: &[Step],
        running: &mut Running,
        cancelled: &AtomicBool,
        capture_error: &Arc<Mutex<Option<String>>>,
    ) -> Result<()> {
        self.check_paths()?;
        for step in steps {
            ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
            let repo = &self.profile.repos[&step.repo];
            let variant = &repo.variants[&step.variant];
            let cwd = self.root.join(&repo.path);
            let log = Arc::new(Mutex::new(logs::Writer::with_limits(
                &self.repo_log(&step.repo),
                self.profile.logs.segment_bytes,
                self.profile.logs.files,
            )?));
            for (index, build) in variant.build.iter().enumerate() {
                ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
                self.record(&step.repo, "building")?;
                log.lock()
                    .unwrap()
                    .append(format!("[lcd] build step {}\n", index + 1).as_bytes())?;
                let build_result = observations::execute(build, &cwd);
                self.save_probe(
                    &step.repo,
                    observations::Kind::Build,
                    observations::Execution {
                        outcome: build_result.outcome,
                        diagnostic: format!(
                            "build step {}: {}",
                            index + 1,
                            build_result.diagnostic
                        ),
                    },
                )?;
                match if build_result.outcome == observations::Outcome::Success {
                    Ok(build_result.diagnostic)
                } else {
                    Err(anyhow::anyhow!(
                        "build {:?}: {}",
                        build_result.outcome,
                        build_result.diagnostic
                    ))
                } {
                    Ok(output) => log.lock().unwrap().append(output.as_bytes())?,
                    Err(error) => {
                        log.lock()
                            .unwrap()
                            .append(format!("[lcd] build failed: {error:#}\n").as_bytes())?;
                        self.record(&step.repo, "build_failed")?;
                        return Err(error).with_context(|| format!("{}:{}: build step {} failed; fix the build and retry lcd up (see lcd logs {})", step.repo, step.variant, index + 1, step.repo));
                    }
                }
            }
            ensure!(!cancelled.load(Ordering::Relaxed), "startup cancelled");
            let mut process = process(&variant.command, &cwd);
            process.stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = process.spawn().with_context(|| {
                format!(
                    "{}: cannot launch configured service; check executable",
                    step.repo
                )
            })?;
            running.captures.push(logs::capture(
                child.stdout.take().unwrap(),
                log.clone(),
                capture_error.clone(),
            ));
            running.captures.push(logs::capture(
                child.stderr.take().unwrap(),
                log,
                capture_error.clone(),
            ));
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
                    let observation = self.save_probe(
                        &step.repo,
                        observations::Kind::Readiness,
                        observations::interpret(
                            observations::execute(&attempt, &cwd),
                            variant.ready_format == lcd_profile::ProbeFormat::Structured,
                        ),
                    )?;
                    if observation.outcome == observations::Outcome::Success {
                        break;
                    }
                    ensure!(
                        Instant::now() < deadline,
                        "{}: readiness {:?}: {}; retry lcd probe",
                        step.repo,
                        observation.outcome,
                        observation.diagnostic
                    );
                    thread::sleep(Duration::from_millis(100));
                    for (name, child) in &mut running.children {
                        ensure!(
                            child.try_wait()?.is_none(),
                            "{name} exited before readiness; inspect lcd logs"
                        );
                    }
                }
            } else {
                self.save_probe(
                    &step.repo,
                    observations::Kind::Readiness,
                    observations::Execution {
                        outcome: observations::Outcome::Unknown,
                        diagnostic: "no readiness criterion configured".into(),
                    },
                )?;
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
/// Finite output capture uses two drainers and a shared 64 KiB budget, never a spool file.
pub fn run(command: &Command, cwd: &Path) -> Result<String> {
    let result = observations::execute(command, cwd);
    ensure!(
        result.outcome == observations::Outcome::Success,
        "command {:?} (failed or timed out): {}; retry after correcting the command/tool",
        result.outcome,
        result.diagnostic
    );
    Ok(result.diagnostic)
}
#[derive(Default)]
struct Running {
    children: Vec<(String, Child)>,
    captures: Vec<logs::Capture>,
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
        self.captures.clear();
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
