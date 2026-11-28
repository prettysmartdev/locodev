//! Unix supervisor, bounded commands, and durable operation history.
#![cfg(unix)]
pub mod browser;
pub mod cancellation;
pub mod logs;
pub mod observations;
pub mod view;
pub mod watch;
use anyhow::{Context, Result, ensure};
use fs2::FileExt;
use lcd_plan::plan;
use lcd_profile::{Command, Profile, Reload};
use lcd_store::Store;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    sync::{Mutex, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

pub mod detached;
pub mod generation;
pub mod gh;
pub mod git;
pub mod leases;
pub mod ownership;
use ownership::{OwnershipLost, exited, signal_owned};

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
    pub fn record(&self, repo: &str, state: &str) -> Result<()> {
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
    pub fn lock(&self) -> Result<EnvironmentLock> {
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
}
pub fn process(command: &Command, cwd: &Path) -> Process {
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
        result.outcome != observations::Outcome::OwnershipUnknown,
        OwnershipLost::error(result.diagnostic.clone())
    );
    ensure!(
        result.outcome == observations::Outcome::Success,
        "command {:?} (failed or timed out): {}; retry after correcting the command/tool",
        result.outcome,
        result.diagnostic
    );
    Ok(result.diagnostic)
}
#[derive(Default)]
pub struct Running {
    pub children: Vec<(String, Child)>,
    pub captures: Vec<(String, logs::Capture)>,
}
impl Running {
    pub fn stop_selected(&mut self, names: &std::collections::BTreeSet<String>) -> Result<()> {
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
    pub fn stop(&mut self) -> Result<()> {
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
            while exited(child).context(OwnershipLost)?.is_none() {
                ensure!(
                    Instant::now() < deadline,
                    OwnershipLost::error(
                        "child cleanup deadline exceeded; preserve lease and retry manual recovery"
                    )
                );
                thread::sleep(Duration::from_millis(10));
            }
            child.wait().context(OwnershipLost)?;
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
/// Explicitly unlock before closing: a concurrent fork may temporarily hold a
/// duplicate descriptor until exec, even though this descriptor is CLOEXEC.
pub struct EnvironmentLock(File);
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
