//! Application-owned lifecycle and compatibility policy over engine mechanisms.
use anyhow::{Context, Result, bail, ensure};
use lcd_engine::{
    Engine, Running, logs, observations,
    ownership::{OwnershipLost, exited},
    process, run,
    view::RepoState,
    watch::{self, Watcher},
};
use lcd_plan::{Step, plan, presence_requirements};
use lcd_profile::{Command, Profile};
use lcd_store::Store;
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
mod actions;
mod control;
mod lifecycle;
pub struct Runtime(Engine);
impl std::ops::Deref for Runtime {
    type Target = Engine;
    fn deref(&self) -> &Engine {
        &self.0
    }
}
impl std::ops::DerefMut for Runtime {
    fn deref_mut(&mut self) -> &mut Engine {
        &mut self.0
    }
}
impl Runtime {
    pub fn new(
        profile: Profile,
        root: PathBuf,
        home: PathBuf,
        path: &Path,
        variant: String,
    ) -> Result<Self> {
        Ok(Self(Engine::new(profile, root, home, path, variant)?))
    }
    pub fn saved(home: &Path, key: &str) -> Result<Self> {
        Ok(Self(Engine::saved(home, key)?))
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
    pub fn supervise(&self, cancelled: Arc<AtomicBool>) -> Result<()> {
        self.control(cancelled)
    }
}

struct SocketGuard(PathBuf);
impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[path = "observations.rs"]
mod evidence_policy;

impl Runtime {
    fn repository_paths(&self) -> Result<Vec<PathBuf>> {
        let mut repos = std::collections::BTreeSet::new();
        for step in plan(&self.profile, &self.variant)? {
            repos.extend(
                self.profile.repos[&step.repo].variants[&step.variant]
                    .requires_build
                    .keys()
                    .cloned(),
            );
            repos.insert(step.repo);
        }
        Ok(repos
            .iter()
            .map(|r| self.root.join(&self.profile.repos[r].path))
            .collect())
    }
    fn leases(&self, service: bool) -> Result<lcd_engine::leases::Leases> {
        self.acquire_leases(&self.repository_paths()?, service, false)
    }
    fn safe_test_leases(&self) -> Result<lcd_engine::leases::Leases> {
        self.acquire_leases(&self.repository_paths()?, false, true)
    }
    pub fn git_leases_for(&self, repos: &[String]) -> Result<lcd_engine::leases::Leases> {
        let selected = plan(&self.profile, &self.variant)?;
        let mut paths = Vec::new();
        for name in repos {
            ensure!(
                selected.iter().any(|s| &s.repo == name),
                "unselected repository {name}"
            );
            paths.push(self.root.join(&self.profile.repos[name].path));
        }
        self.acquire_leases(&paths, false, false)
    }
}
