//! Typed, bounded evidence. Observation never authorizes ownership.
use crate::{Running, logs, process};
use lcd_profile::Command;
pub use lcd_store::evidence::{Kind, Observation, Outcome};
use std::{
    io::Read,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub struct Execution {
    pub outcome: Outcome,
    pub diagnostic: String,
}
pub fn execute(command: &Command, cwd: &Path) -> Execution {
    execute_cancel(command, cwd, &std::sync::atomic::AtomicBool::new(false))
}
pub fn execute_cancel(
    command: &Command,
    cwd: &Path,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Execution {
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Execution {
            outcome: Outcome::Failure,
            diagnostic: "cancelled before launch".into(),
        };
    }
    let mut p = process(command, cwd);
    p.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match p.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Execution {
                outcome: Outcome::Unavailable,
                diagnostic: format!("cannot start configured executable: {}", e.kind()),
            };
        }
    };
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    fn drain(
        mut input: impl Read + std::os::fd::AsRawFd + Send + 'static,
        bytes: Arc<Mutex<Vec<u8>>>,
        done: Arc<std::sync::atomic::AtomicBool>,
    ) -> thread::JoinHandle<()> {
        // Nonblocking reads bound completion even if a descendant escapes its group.
        unsafe {
            let flags = libc::fcntl(input.as_raw_fd(), libc::F_GETFL);
            libc::fcntl(input.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        thread::spawn(move || {
            let mut buf = [0; 8192];
            loop {
                match input.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut out = bytes.lock().unwrap();
                        let keep = n.min(65536usize.saturating_sub(out.len()));
                        out.extend_from_slice(&buf[..keep]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if done.load(std::sync::atomic::Ordering::Relaxed) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
                if done.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
            }
        })
    }
    let stdout = drain(child.stdout.take().unwrap(), bytes.clone(), done.clone());
    let stderr = drain(child.stderr.take().unwrap(), bytes.clone(), done.clone());
    let mut running = Running {
        children: vec![("probe".into(), child)],
        captures: Vec::new(),
    };
    let deadline = Instant::now() + Duration::from_secs(command.timeout_secs);
    let outcome = loop {
        match crate::exited(&running.children[0].1) {
            Ok(Some(status)) => {
                break if status.success() {
                    Outcome::Success
                } else {
                    Outcome::Failure
                };
            }
            Err(_) => break Outcome::Unavailable,
            _ => (),
        }
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            break Outcome::Failure;
        }
        if Instant::now() >= deadline {
            break Outcome::Timeout;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let cleanup = running.stop();
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    // Escaped descendants cannot hold finite command capture open.
    let _ = stdout.join();
    let _ = stderr.join();
    let data = bytes.lock().unwrap();
    let mut diagnostic = logs::safe(&String::from_utf8_lossy(&data));
    for value in command.env.values().filter(|value| !value.is_empty()) {
        diagnostic = diagnostic.replace(value, "[redacted]");
    }
    let truncated = data.len() == 65536 || diagnostic.len() > 65536;
    if diagnostic.len() > 65536 {
        let mut end = 65536;
        while !diagnostic.is_char_boundary(end) {
            end -= 1;
        }
        diagnostic.truncate(end);
    }
    if truncated {
        diagnostic.push_str("\n[diagnostic truncated at 64 KiB]");
    }
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        diagnostic.insert_str(0, "cancelled; ");
    }
    if let Err(error) = cleanup {
        return Execution {
            outcome: Outcome::Unavailable,
            diagnostic: format!("ownership unknown: {error:#}"),
        };
    }
    Execution {
        outcome,
        diagnostic,
    }
}
/// Structured contract: exactly `status = "success"` or `status = "failure"` in TOML.
/// Nonzero exits, unavailable tools and timeouts take precedence over interpretation.
pub fn interpret(mut result: Execution, structured: bool) -> Execution {
    if structured && result.outcome == Outcome::Success {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Report {
            status: String,
        }
        result.outcome = match toml::from_str::<Report>(&result.diagnostic) {
            Ok(r) if r.status == "success" => Outcome::Success,
            Ok(r) if r.status == "failure" => Outcome::Failure,
            _ => Outcome::Malformed,
        };
    }
    result
}
pub fn git(cwd: &Path) -> Execution {
    let c = Command {
        argv: vec![
            "git".into(),
            "--no-optional-locks".into(),
            "status".into(),
            "--porcelain=v2".into(),
            "--branch".into(),
            "--untracked-files=normal".into(),
        ],
        env: Default::default(),
        timeout_secs: 5,
    };
    let mut r = execute(&c, cwd);
    if r.outcome == Outcome::Success {
        let detached = r
            .diagnostic
            .lines()
            .any(|l| l == "# branch.head (detached)");
        let conflict = r.diagnostic.lines().any(|l| l.starts_with("u "));
        let dirty = r
            .diagnostic
            .lines()
            .any(|l| !l.starts_with('#') && !l.is_empty());
        r.diagnostic = format!("detached={detached}, conflicted={conflict}, dirty={dirty}");
    }
    r
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpretation_and_freshness() {
        for (text, expected) in [
            ("status='success'", Outcome::Success),
            ("status='failure'", Outcome::Failure),
            ("healthy", Outcome::Malformed),
        ] {
            assert_eq!(
                interpret(
                    Execution {
                        outcome: Outcome::Success,
                        diagnostic: text.into()
                    },
                    true
                )
                .outcome,
                expected
            );
        }
        let o = Observation {
            kind: Kind::Readiness,
            subject: "a".into(),
            generation: "1".into(),
            timestamp: 10,
            outcome: Outcome::Success,
            diagnostic: String::new(),
        };
        assert_eq!(o.fresh_outcome(41, 30), Outcome::Stale);
        assert_eq!(o.fresh_outcome(20, 30), Outcome::Success);
    }
    #[test]
    fn bounded_output_and_distinct_failures() {
        let t = tempfile::tempdir().unwrap();
        for (argv, expected) in [
            (vec!["missing-lcd-test-executable"], Outcome::Unavailable),
            (vec!["sh", "-c", "exit 2"], Outcome::Failure),
            (vec!["sh", "-c", "sleep 10"], Outcome::Timeout),
            (vec!["sh", "-c", "yes x | head -c 100000"], Outcome::Success),
        ] {
            let r = execute(
                &Command {
                    argv: argv.into_iter().map(String::from).collect(),
                    env: Default::default(),
                    timeout_secs: 1,
                },
                t.path(),
            );
            assert_eq!(r.outcome, expected);
            assert!(r.diagnostic.len() < 66000);
        }
    }
}

#[cfg(test)]
mod git_tests {
    use super::*;
    #[test]
    fn local_git_distinguishes_clean_dirty_detached_and_conflicted() {
        let tmp = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let result = std::process::Command::new("git")
                .args(args)
                .current_dir(tmp.path())
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.email", "fixture@example.invalid"]);
        run(&["config", "user.name", "Fixture"]);
        std::fs::write(tmp.path().join("file"), "base\n").unwrap();
        run(&["add", "file"]);
        run(&["commit", "-m", "base"]);
        assert!(git(tmp.path()).diagnostic.contains("dirty=false"));
        std::fs::write(tmp.path().join("untracked"), "x").unwrap();
        assert!(git(tmp.path()).diagnostic.contains("dirty=true"));
        run(&["checkout", "--detach"]);
        assert!(git(tmp.path()).diagnostic.contains("detached=true"));
        run(&["checkout", "-b", "other"]);
        std::fs::write(tmp.path().join("file"), "other\n").unwrap();
        run(&["commit", "-am", "other"]);
        run(&["checkout", "main"]);
        std::fs::write(tmp.path().join("file"), "main\n").unwrap();
        run(&["commit", "-am", "main"]);
        let merged = std::process::Command::new("git")
            .args(["merge", "other"])
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert!(!merged.status.success());
        assert!(git(tmp.path()).diagnostic.contains("conflicted=true"));
    }
}

use anyhow::{Result, ensure};
use lcd_plan::{plan, presence_requirements};
use lcd_store::Store;
impl crate::Engine {
    pub fn evidence(&self) -> Result<Vec<self::Observation>> {
        let mut evidence = Store::open(&self.home.join("data/db.sqlite"))?.evidence(&self.key)?;
        let live = self.request("ready").is_ok_and(|s| s == "ready");
        for step in plan(&self.profile, &self.variant)? {
            evidence.push(self::Observation {
                kind: self::Kind::Liveness,
                subject: step.repo,
                generation: self.generation(),
                timestamp: self::now(),
                outcome: if live {
                    self::Outcome::Success
                } else {
                    self::Outcome::Unknown
                },
                diagnostic: if live {
                    "live supervisor reports running"
                } else {
                    "supervisor unavailable; history does not establish liveness"
                }
                .into(),
            });
        }
        Ok(evidence)
    }
    pub(crate) fn save_probe(
        &self,
        subject: &str,
        kind: self::Kind,
        result: self::Execution,
    ) -> Result<self::Observation> {
        let observation = self::Observation {
            kind,
            subject: subject.into(),
            generation: self.generation(),
            timestamp: self::now(),
            outcome: result.outcome,
            diagnostic: result.diagnostic,
        };
        Store::open(&self.home.join("data/db.sqlite"))?.save_evidence(&self.key, &observation)?;
        Ok(observation)
    }
    pub fn probe(&self, doctor: bool, mut progress: impl FnMut(String)) -> Result<()> {
        use self::{Execution, Kind, Outcome};
        let mut failed = false;
        let mut failures = Vec::new();
        for (name, _) in presence_requirements(&self.profile, &self.variant)? {
            let present = self.root.join(&self.profile.repos[&name].path).is_dir();
            let o = self.save_probe(
                &name,
                Kind::Presence,
                Execution {
                    outcome: if present {
                        Outcome::Success
                    } else {
                        Outcome::Failure
                    },
                    diagnostic: if present {
                        "present"
                    } else {
                        "missing; clone repository at configured path"
                    }
                    .into(),
                },
            )?;
            failed |= !present;
            progress(o.display(self::now()));
        }
        for step in plan(&self.profile, &self.variant)? {
            let repo = &self.profile.repos[&step.repo];
            let variant = &repo.variants[&step.variant];
            let cwd = self.root.join(&repo.path);
            let checks = if doctor {
                repo.prerequisites
                    .iter()
                    .map(|c| (Kind::Prerequisite, c, false))
                    .collect::<Vec<_>>()
            } else {
                repo.probe
                    .iter()
                    .map(|c| {
                        (
                            Kind::State,
                            c,
                            repo.probe_format == lcd_profile::ProbeFormat::Structured,
                        )
                    })
                    .chain(variant.ready.iter().map(|c| {
                        (
                            Kind::Readiness,
                            c,
                            variant.ready_format == lcd_profile::ProbeFormat::Structured,
                        )
                    }))
                    .collect()
            };
            if !doctor && variant.ready.is_none() {
                progress(
                    self.save_probe(
                        &step.repo,
                        Kind::Readiness,
                        Execution {
                            outcome: Outcome::Unknown,
                            diagnostic: "no readiness criterion configured".into(),
                        },
                    )?
                    .display(self::now()),
                );
            }
            for (index, (kind, command, structured)) in checks.into_iter().enumerate() {
                let subject = if doctor {
                    format!("{} prerequisite {}", step.repo, index + 1)
                } else {
                    step.repo.clone()
                };
                let o = self.save_probe(
                    &subject,
                    kind,
                    self::interpret(self::execute(command, &cwd), structured),
                )?;
                failed |= o.outcome != Outcome::Success;
                if o.outcome != Outcome::Success {
                    failures.push(o.display(self::now()));
                }
                progress(o.display(self::now()));
            }
            if !doctor {
                progress(
                    self.save_probe(&step.repo, Kind::Repository, self::git(&cwd))?
                        .display(self::now()),
                );
            }
        }
        ensure!(
            !failed,
            "one or more checks failed: {}; inspect typed evidence and retry lcd probe or lcd doctor",
            failures.join("; ")
        );
        Ok(())
    }
}
