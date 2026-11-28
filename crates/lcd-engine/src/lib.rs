//! Unix supervisor, bounded commands, and durable operation history.
#![cfg(unix)]
pub mod logs;
pub mod observations;
pub mod view;
use view::RepoState;
mod watch;
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use lcd_plan::{Step, plan, presence_requirements};
use lcd_profile::{Command, Profile, Reload};
use lcd_store::Store;
use std::{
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
use watch::Watcher;

mod control;
pub mod detached;
pub mod generation;
pub mod gh;
pub mod git;
mod leases;
mod ownership;
use ownership::{exited, signal_owned};

pub struct Engine {
    repo_progress: Mutex<std::collections::BTreeMap<String, view::RepoProgress>>,
    pub profile: Profile,
    pub root: PathBuf,
    pub home: PathBuf,
    pub key: String,
    pub variant: String,
    pub profile_path: PathBuf,
    pub operation: Option<i64>,
    pub active_operation: std::sync::atomic::AtomicI64,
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
        let identity = format!("{}\0{}", profile_path.display(), root.display());
        let hash = identity.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
        Ok(Self {
            repo_progress: Mutex::new(Default::default()),
            profile,
            root,
            home,
            key: format!("{hash:016x}"),
            variant,
            profile_path: profile_path.to_path_buf(),
            operation: None,
            active_operation: std::sync::atomic::AtomicI64::new(0),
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
    pub fn down(&self) -> Result<String> {
        if UnixStream::connect(self.socket()).is_ok() {
            return self.request(&format!("down {}", self.generation()));
        }
        let _lock = self.lock()?;
        for entry in fs::read_dir(self.home.join("data"))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "owner")
                && fs::read_to_string(&path)?.contains(&format!("environment={}", self.key))
            {
                bail!(
                    "unknown/unowned after supervisor loss; inspect {} and its ownership journal, verify and stop surviving foreground processes manually, then remove this fence after cleanup; persisted PIDs never authorize signals",
                    path.display()
                );
            }
        }
        Ok("Environment already stopped (no owned service fences)\n".into())
    }
    pub fn status(&self) -> String {
        self.request("status").unwrap_or_else(|_| format!("Environment {} generation {} state unknown: supervisor unavailable. Inspect lcd logs and use lcd --environment {} down for ownership-fence recovery instructions before starting services.\n", self.key, self.generation(), self.key))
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
            if action == "test"
                && steps
                    .iter()
                    .all(|s| self.profile.repos[&s.repo].test_safe_while_running)
            {
                Some(self.safe_test_leases()?)
            } else {
                Some(self.leases(false)?)
            }
        } else {
            None
        };
        let mut failed = false;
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
                });
                let output = match output {
                    Ok(output) => {
                        self.record(&step.repo, &format!("{action} completed"))?;
                        output
                    }
                    Err(error) => {
                        self.record(&step.repo, &format!("{action} failed"))?;
                        progress(format!("{error:#}"));
                        failed = true;
                        continue;
                    }
                };
                if !output.trim().is_empty() {
                    progress(output);
                }
            }
            progress(format!("{}: {action} complete", step.repo));
        }
        ensure!(
            !failed,
            "{action} failed for one or more repositories; successful per-repo outcomes retained; correct the failed commands before retry"
        );
        Ok(())
    }
    fn lock(&self) -> Result<EnvironmentLock> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.home.join("data").join(format!("{}.lock", self.key)))?;
        file.try_lock_exclusive().context(
            "environment is busy or running; use lcd down before pull/test or another up",
        )?;
        Ok(EnvironmentLock(file))
    }
    pub fn supervise(&self, cancelled: Arc<AtomicBool>) -> Result<()> {
        self.control(cancelled)
    }
    fn work(
        &self,
        cancelled: &AtomicBool,
        phase: &Mutex<String>,
        capture_error: &Arc<Mutex<Option<String>>>,
    ) -> Result<()> {
        self.check_paths()?;
        let steps = plan(&self.profile, &self.variant)?;
        for step in &steps {
            self.set_repo_state(&step.repo, RepoState::Desired, 0);
        }
        let mut running = Running::default();
        let result = (|| -> Result<()> {
            let mut changes = watch::Changes::new(self.scan()?);
            let clock = Instant::now();
            let mut failed = std::collections::BTreeSet::new();
            let mut before_scan_error = None;
            for step in &steps {
                for command in &self.profile.repos[&step.repo].prerequisites {
                    *phase.lock().unwrap() = format!("{}: prerequisites", step.repo);
                    self.set_repo_state(&step.repo, RepoState::Prerequisites, 0);
                    let result = observations::execute_cancel(
                        command,
                        &self.root.join(&self.profile.repos[&step.repo].path),
                        cancelled,
                    );
                    self.save_probe(
                        &step.repo,
                        observations::Kind::Prerequisite,
                        observations::Execution {
                            outcome: result.outcome,
                            diagnostic: result.diagnostic.clone(),
                        },
                    )?;
                    ensure!(
                        result.outcome == observations::Outcome::Success,
                        "{}: prerequisite failed: {}",
                        step.repo,
                        result.diagnostic
                    );
                }
            }
            self.start(&steps, &mut running, cancelled, capture_error, phase)?;
            let mut last_watch = Instant::now();
            while !cancelled.load(Ordering::Relaxed) {
                for (name, child) in &mut running.children {
                    if let Some(status) = exited(child)? {
                        self.record(
                            name,
                            "unknown: foreground service exited; inspect escaped descendants",
                        )?;
                        bail!(
                            "{name} exited unexpectedly ({status}); foreground ownership lost; inspect descendants before recovery"
                        );
                    }
                }
                if last_watch.elapsed() >= watch::INTERVAL {
                    let next = match self.scan() {
                        Ok(next) => {
                            if let Some(previous) = before_scan_error.take() {
                                *phase.lock().unwrap() = previous;
                            }
                            next
                        }
                        Err(error) => {
                            if before_scan_error.is_none() {
                                before_scan_error = Some(phase.lock().unwrap().clone());
                            }
                            *phase.lock().unwrap() = format!("degraded: {error:#}");
                            last_watch = Instant::now();
                            thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                    };
                    let changed = changes.observe(next, clock.elapsed());
                    if !changed.is_empty() {
                        let mut affected =
                            lcd_plan::affected(&self.profile, &self.variant, &changed)?;
                        // A later edit retries any failed closure too, so dependencies cannot
                        // be launched while a prerequisite remains stopped.
                        let mut names = changed;
                        names.extend(failed.iter().cloned());
                        if !failed.is_empty() {
                            affected = lcd_plan::affected(&self.profile, &self.variant, &names)?;
                        }
                        let generation = lcd_store::Generation {
                            id: self.generation(),
                            environment: self.key.clone(),
                            profile: self.profile_path.to_string_lossy().into(),
                            root: self.root.to_string_lossy().into(),
                            variant: self.variant.clone(),
                            configuration: format!("fingerprint:{}", self.generation()),
                        };
                        let id = Store::open(&self.home.join("data/db.sqlite"))?
                            .begin(&generation, "reload")?;
                        self.active_operation.store(id, Ordering::Relaxed);
                        *phase.lock().unwrap() = "stopping for reload".into();
                        let names: std::collections::BTreeSet<_> =
                            affected.iter().map(|s| s.repo.clone()).collect();
                        for name in &names {
                            self.set_repo_state(name, RepoState::Stopping, 0);
                        }
                        running.stop_selected(&names)?;
                        match self.start(&affected, &mut running, cancelled, capture_error, phase) {
                            Ok(()) => {
                                failed.clear();
                            }
                            Err(error) => {
                                if format!("{error:#}").contains("exited")
                                    || format!("{error:#}").contains("ownership unknown")
                                {
                                    return Err(error);
                                }
                                running.stop_selected(&names)?;
                                Store::open(&self.home.join("data/db.sqlite"))?.finish(
                                    &self.key,
                                    id,
                                    lcd_store::Outcome::Failed,
                                )?;
                                self.record("*", &format!("reload failed: {error:#}"))?;
                                for name in &names {
                                    self.set_repo_state(name, RepoState::Degraded, 0);
                                }
                                *phase.lock().unwrap() = format!(
                                    "degraded: reload failed for {names:?}: {error:#}; fix inputs and edit a watched file to retry, or lcd down"
                                );
                                failed = names;
                            }
                        }
                        // Restore global dependency order for eventual reverse-order shutdown.
                        running
                            .children
                            .sort_by_key(|(name, _)| steps.iter().position(|s| &s.repo == name));
                    }
                    last_watch = Instant::now();
                }
                thread::sleep(Duration::from_millis(20));
            }
            *phase.lock().unwrap() = "stopping".into();
            Ok(())
        })();
        for (name, _) in &running.children {
            self.set_repo_state(name, RepoState::Stopping, 0);
        }
        running.stop()?;
        result
    }
    fn start(
        &self,
        steps: &[Step],
        running: &mut Running,
        cancelled: &AtomicBool,
        capture_error: &Arc<Mutex<Option<String>>>,
        phase: &Mutex<String>,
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
                *phase.lock().unwrap() = format!("{}: building", step.repo);
                self.set_repo_state(&step.repo, RepoState::Building, index + 1);
                self.record(&step.repo, "building")?;
                log.lock()
                    .unwrap()
                    .append(format!("[lcd] build step {}\n", index + 1).as_bytes())?;
                let build_result = observations::execute_cancel(build, &cwd, cancelled);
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
            *phase.lock().unwrap() = format!("{}: starting", step.repo);
            self.set_repo_state(&step.repo, RepoState::Starting, 0);
            let mut process = process(&variant.command, &cwd);
            process.stdout(Stdio::piped()).stderr(Stdio::piped());
            let mut child = process.spawn().with_context(|| {
                format!(
                    "{}: cannot launch configured service; check executable",
                    step.repo
                )
            })?;
            running.captures.push((
                step.repo.clone(),
                logs::capture(
                    child.stdout.take().unwrap(),
                    log.clone(),
                    capture_error.clone(),
                ),
            ));
            running.captures.push((
                step.repo.clone(),
                logs::capture(child.stderr.take().unwrap(), log, capture_error.clone()),
            ));
            running.children.push((step.repo.clone(), child));
            self.journal_child(&step.repo, running.children.last().unwrap().1.id(), &cwd)?;
            if let Some(check) = &variant.ready {
                self.set_repo_state(&step.repo, RepoState::Readiness, 0);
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
                            observations::execute_cancel(&attempt, &cwd, cancelled),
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
                            exited(child)?.is_none(),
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
                    exited(child)?.is_none(),
                    "{name} exited during startup; inspect lcd logs"
                );
            }
            self.record(&step.repo, "running")?;
            self.set_repo_state(&step.repo, RepoState::Running, 0);
        }
        let id = self.active_operation.load(Ordering::Relaxed);
        if id > 0 {
            Store::open(&self.home.join("data/db.sqlite"))?.finish(
                &self.key,
                id,
                lcd_store::Outcome::Completed,
            )?;
        }
        *phase.lock().unwrap() = "ready".into();
        Ok(())
    }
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
    captures: Vec<(String, logs::Capture)>,
}
impl Running {
    fn stop_selected(&mut self, names: &std::collections::BTreeSet<String>) -> Result<()> {
        let (selected, retained) = self
            .children
            .drain(..)
            .partition(|(name, _)| names.contains(name));
        self.children = retained;
        let (captures, retained) = self
            .captures
            .drain(..)
            .partition(|(name, _)| names.contains(name));
        self.captures = retained;
        let mut selected = Running {
            children: selected,
            captures,
        };
        selected.stop()
    }
    fn stop(&mut self) -> Result<()> {
        for (_, child) in self.children.iter_mut().rev() {
            // The supervisor created each process group and retains its Child handle.
            signal_owned(child, libc::SIGTERM)?;
        }
        if !self.children.is_empty() {
            thread::sleep(Duration::from_millis(200));
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        for (_, child) in self.children.iter_mut().rev() {
            signal_owned(child, libc::SIGKILL)?;
        }
        while let Some((_, child)) = self.children.last_mut() {
            while exited(child)
                .context("ownership unknown: cannot verify child exit")?
                .is_none()
            {
                ensure!(
                    Instant::now() < deadline,
                    "ownership unknown: child cleanup deadline exceeded; preserve lease and retry manual recovery"
                );
                thread::sleep(Duration::from_millis(10));
            }
            child
                .wait()
                .context("ownership unknown: cannot reap child")?;
            self.children.pop();
        }
        self.captures.clear();
        Ok(())
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
struct SocketGuard(PathBuf);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Explicitly unlock before closing: a concurrent fork may temporarily hold a
/// duplicate descriptor until exec, even though this descriptor is CLOEXEC.
struct EnvironmentLock(File);
impl Drop for EnvironmentLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}
#[cfg(test)]
mod lock_tests {
    use super::*;
    #[test]
    fn release_does_not_wait_for_a_duplicated_descriptor_to_close() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("environment.lock");
        let file = File::create(&path).unwrap();
        file.try_lock_exclusive().unwrap();
        // dup has the same flock lifetime semantics as a descriptor inherited
        // by a concurrent fork. Keep it alive across the owner's release.
        let duplicate = file.try_clone().unwrap();
        let guard = EnvironmentLock(file);
        assert!(File::open(&path).unwrap().try_lock_exclusive().is_err());
        drop(guard);
        File::open(&path).unwrap().try_lock_exclusive().unwrap();
        drop(duplicate);
    }
}
