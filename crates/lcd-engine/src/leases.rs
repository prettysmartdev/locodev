//! Canonical worktree leases. Crash fences are deliberately not expired by time or PID.
use crate::*;
use std::collections::BTreeSet;

pub struct Leases {
    _files: Vec<File>,
    markers: Vec<PathBuf>,
}
impl Leases {
    /// Detached single-threaded workers pass locks to Git children. If the
    /// worker dies, surviving children retain exclusion until they exit.
    pub fn protect_children(&self) -> Result<()> {
        use std::os::fd::AsRawFd;
        for file in &self._files {
            let fd = file.as_raw_fd();
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            ensure!(
                flags >= 0
                    && unsafe { libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) } >= 0,
                "cannot pass mutation lease to child"
            );
        }
        Ok(())
    }
    pub fn release(&mut self) -> Result<()> {
        for path in &self.markers {
            fs::remove_file(path)?;
        }
        self.markers.clear();
        Ok(())
    }
}
impl Engine {
    pub fn acquire_leases(
        &self,
        repositories: &[PathBuf],
        service: bool,
        safe: bool,
    ) -> Result<Leases> {
        let mut paths = BTreeSet::new();
        for repository in repositories {
            let mut path = repository.canonicalize()?;
            let git = observations::execute(
                &Command {
                    argv: vec!["git".into(), "rev-parse".into(), "--show-toplevel".into()],
                    env: Default::default(),
                    timeout_secs: 5,
                },
                &path,
            );
            if git.outcome == observations::Outcome::Success {
                path = PathBuf::from(git.diagnostic.trim()).canonicalize()?;
            }
            // Separate worktrees have independent working files. Aliases/symlinks collide.
            if !service
                && !safe
                && let Ok(common) = crate::git::text(
                    &path,
                    &["rev-parse", "--path-format=absolute", "--git-common-dir"],
                )
            {
                paths.insert(PathBuf::from(common).canonicalize()?);
            }
            paths.insert(path);
        }
        let mut result = Leases {
            _files: Vec::new(),
            markers: Vec::new(),
        };
        for path in paths {
            let hash = path
                .as_os_str()
                .as_encoded_bytes()
                .iter()
                .fold(0xcbf29ce484222325u64, |h, b| {
                    (h ^ *b as u64).wrapping_mul(0x100000001b3)
                });
            let base = self.home.join("data").join(format!("repo-{hash:016x}"));
            let operation = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(base.with_extension("operation.lock"))?;
            if service || safe {
                FileExt::try_lock_shared(&operation).with_context(|| format!("repository {} busy with a mutation; wait for completion or cancel the operation", path.display()))?;
            } else {
                operation.try_lock_exclusive().with_context(|| format!("repository {} busy; owner: {}. Plan: stop the owning environment, run the operation, then restart; lcd never stops services implicitly", path.display(), fs::read_to_string(base.with_extension("owner")).unwrap_or_else(|_| "temporary operation".into())))?;
            }
            result._files.push(operation);
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(base.with_extension("lock"))?;
            if safe {
                // A crash fence must not be bypassed by the safe-test capability.
                let marker = base.with_extension("owner");
                if marker.exists() {
                    let owner = fs::read_to_string(&marker)?;
                    let key = owner
                        .split_whitespace()
                        .find_map(|s| s.strip_prefix("environment="))
                        .context("malformed owner fence; inspect manually")?;
                    let live = Engine::saved(&self.home, key)?.request("status").is_ok();
                    ensure!(
                        live,
                        "unknown/unowned service at {}; reconcile {} before testing",
                        path.display(),
                        marker.display()
                    );
                }
                continue;
            }
            lock.try_lock_exclusive().with_context(|| format!("repository {} busy; owner: {}. Stop the owning environment before mutation; plan: down, run operation, up", path.display(), fs::read_to_string(base.with_extension("owner")).unwrap_or_else(|_| "temporary operation".into())))?;
            let marker = base.with_extension("owner");
            ensure!(
                !marker.exists(),
                "repository {} unknown/unowned after owner loss: {}. Do not launch duplicates. Inspect the ownership journal and foreground process tree manually, stop surviving services with verified OS tools, then remove {} only after cleanup",
                path.display(),
                fs::read_to_string(&marker).unwrap_or_default(),
                marker.display()
            );
            result._files.push(lock);
            if service {
                result.markers.push(marker);
            }
        }
        // No marker or command is written until the entire set is held.
        let mut written = Vec::new();
        for marker in &result.markers {
            let write = (|| -> Result<()> {
                let mut file = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(marker)?;
                writeln!(
                    file,
                    "environment={} generation={} journal={}",
                    self.key,
                    self.generation(),
                    self.ownership_journal().display()
                )?;
                file.sync_all()?;
                Ok(())
            })();
            if let Err(error) = write {
                let _ = fs::remove_file(marker);
                for path in written {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
            written.push(marker);
        }
        Ok(result)
    }
    fn ownership_journal(&self) -> PathBuf {
        self.home
            .join("data")
            .join(format!("{}-{}.ownership", self.key, self.generation()))
    }
    pub fn journal_child(&self, repo: &str, pid: u32, cwd: &Path) -> Result<()> {
        // Diagnostic evidence only. This implementation never adopts/signals persisted PIDs.
        #[cfg(target_os = "linux")]
        let identity = fs::read_to_string(format!("/proc/{pid}/stat"))
            .unwrap_or_else(|_| "identity unavailable".into());
        #[cfg(not(target_os = "linux"))]
        let identity = "platform identity unavailable; manual reconciliation required".to_string();
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.ownership_journal())?;
        writeln!(
            file,
            "generation={} repo={repo} pid={pid} cwd={} identity={identity}",
            self.generation(),
            cwd.display()
        )?;
        file.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn engine(temp: &Path, profile: &str, path: &str) -> Engine {
        let source = format!(
            r#"schema=1
name="lease"
default_variant="dev"
[variants.dev]
a="dev"
[repos.a]
path="{path}"
[repos.a.variants.dev]
command={{argv=["sleep","60"]}}
"#
        );
        let file = temp.join(profile);
        fs::write(&file, &source).unwrap();
        Engine::new(
            Profile::parse(&source).unwrap(),
            temp.into(),
            temp.join("home"),
            &file,
            "dev".into(),
        )
        .unwrap()
    }
    #[test]
    fn linked_worktrees_share_mutation_exclusion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::create_dir(&path).unwrap();
        crate::git::run(&path, &["init", "-b", "main"]).unwrap();
        crate::git::run(
            &path,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.test",
                "commit",
                "--allow-empty",
                "-m",
                "initial",
            ],
        )
        .unwrap();
        crate::git::run(&path, &["worktree", "add", "-b", "other", "../b"]).unwrap();
        let a = engine(dir.path(), "a.toml", "a");
        let b = engine(dir.path(), "b.toml", "b");
        let first = a.acquire_leases(&[a.root.join("a")], false, false).unwrap();
        assert!(b.acquire_leases(&[b.root.join("b")], false, false).is_err());
        drop(first);
        assert!(b.acquire_leases(&[b.root.join("b")], false, false).is_ok());
    }
    #[test]
    fn aliases_conflict_disjoint_proceed_and_loss_never_allows_takeover() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("a")).unwrap();
        fs::create_dir(temp.path().join("b")).unwrap();
        std::os::unix::fs::symlink(temp.path().join("a"), temp.path().join("alias")).unwrap();
        let a = engine(temp.path(), "a.toml", "a");
        let alias = engine(temp.path(), "alias.toml", "alias");
        let b = engine(temp.path(), "b.toml", "b");
        let mut live = a.acquire_leases(&[a.root.join("a")], true, false).unwrap();
        assert!(
            alias
                .acquire_leases(&[alias.root.join("alias")], true, false)
                .is_err()
        );
        assert!(b.acquire_leases(&[b.root.join("b")], false, false).is_ok());
        // A lock alone is insufficient evidence for safe tests; a live socket is required.
        assert!(a.acquire_leases(&[a.root.join("a")], false, true).is_err());
        live.release().unwrap();
        drop(live);
        let lost = a.acquire_leases(&[a.root.join("a")], true, false).unwrap();
        drop(lost); // crash: lock gone, durable fence remains
        assert!(
            alias
                .acquire_leases(&[alias.root.join("alias")], true, false)
                .err()
                .unwrap()
                .to_string()
                .contains("unknown/unowned")
        );
        assert!(a.acquire_leases(&[a.root.join("a")], false, true).is_err());
    }
}
