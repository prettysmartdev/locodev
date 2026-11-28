use crate::{BrowserAdapter, EnvironmentContext, ProcessAdapter};
use anyhow::{Context, Result, bail};
use lcd_engine::Engine;
use std::{
    io::{self, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
pub struct System;
impl ProcessAdapter for System {
    fn launch_git(
        &self,
        context: &EnvironmentContext,
        group: &str,
        phase: &str,
        revision: i64,
    ) -> Result<()> {
        let e = context.engine();
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("--home")
            .arg(&e.home)
            .arg("--profile")
            .arg(&context.generation().profile)
            .arg("--variant")
            .arg(&e.variant)
            .arg("--snapshot-root")
            .arg(&e.root)
            .args(["git-worker", group, phase, &revision.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
        let diagnostic = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(e.home.join("data/git-worker.log"))?;
        command.stderr(diagnostic);
        use std::os::unix::process::CommandExt;
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        let handoff = child
            .stdin
            .take()
            .context("worker input missing")?
            .write_all(context.source().as_bytes());
        if let Err(error) = handoff {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let accepted = (|| -> Result<()> {
            loop {
                if let Some((saved_revision, document)) =
                    lcd_store::Store::open(&e.home.join("data/db.sqlite"))?
                        .git_group(&e.key, group)?
                {
                    let state: crate::GitGroup = toml::from_str(&document)?;
                    if saved_revision > revision && state.phase.starts_with(&format!("{phase} ")) {
                        return Ok(());
                    }
                }
                if let Some(status) = child.try_wait()? {
                    bail!(
                        "Git worker exited before acceptance ({status}); inspect data/git-worker.log and show the group before retry"
                    );
                }
                if Instant::now() >= deadline {
                    bail!(
                        "Git worker acceptance uncertain; show the group and inspect data/git-worker.log before retry"
                    );
                }
                thread::sleep(Duration::from_millis(20));
            }
        })();
        thread::spawn(move || {
            let _ = child.wait();
        });
        accepted
    }
    fn launch(&self, context: &EnvironmentContext) -> Result<()> {
        up(context.engine(), context, None)
    }
    fn launch_operation(&self, context: &EnvironmentContext, operation: Option<i64>) -> Result<()> {
        up(context.engine(), context, operation)
    }
}
impl BrowserAdapter for System {
    fn open(&self, url: &str) -> Result<()> {
        open_url(url)
    }
}
fn up(engine: &Engine, context: &EnvironmentContext, operation: Option<i64>) -> Result<()> {
    if engine.request("status").is_ok() {
        bail!("environment already running; use lcd down before selecting or starting a variant");
    }
    engine.check_paths()?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("--home")
        .arg(&engine.home)
        .arg("--profile")
        .arg(&context.generation().profile)
        .arg("--variant")
        .arg(&engine.variant)
        .arg("--snapshot-root")
        .arg(&engine.root);
    if let Some(id) = operation {
        command.arg("--operation-id").arg(id.to_string());
    }
    command
        .arg("supervise")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    // Detach the supervisor from this terminal session.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    // Pipe the immutable source; do not persist environment values or re-read an edited file.
    let handed_off = child
        .stdin
        .take()
        .context("missing supervisor input")?
        .write_all(context.source().as_bytes());
    if let Err(error) = handed_off {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error).context("supervisor snapshot handoff failed");
    }
    let budget: u64 = lcd_plan::plan(&engine.profile, &engine.variant)?
        .iter()
        .map(|step| {
            let repo = &engine.profile.repos[&step.repo];
            repo.prerequisites
                .iter()
                .map(|c| c.timeout_secs + 1)
                .sum::<u64>()
                + repo.variants[&step.variant]
                    .build
                    .iter()
                    .map(|c| c.timeout_secs + 1)
                    .sum::<u64>()
                + repo.variants[&step.variant]
                    .ready
                    .as_ref()
                    .map_or(0, |c| c.timeout_secs + 2)
        })
        .sum();
    let deadline = Instant::now() + Duration::from_secs(budget + 15);
    loop {
        if let Some(status) = child.try_wait()? {
            let diagnostic = lcd_engine::logs::read(&engine.log(), None)
                .map(|p| p.text)
                .unwrap_or_default();
            bail!(
                "startup failed ({status}); inspect {} or lcd logs: {diagnostic}",
                engine.log().display()
            );
        }
        if engine.request("ready").is_ok_and(|s| s == "ready") {
            break;
        }
        if Instant::now() >= deadline {
            unsafe {
                libc::kill(child.id() as i32, libc::SIGTERM);
            }
            bail!("startup deadline exceeded; stopping supervisor; inspect lcd logs");
        }
        thread::sleep(Duration::from_millis(100));
    }

    Ok(())
}
fn open_url(url: &str) -> Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    lcd_engine::run(
        &lcd_profile::Command {
            argv: vec![opener.into(), url.into()],
            env: Default::default(),
            timeout_secs: 10,
        },
        std::path::Path::new("/"),
    )
    .with_context(|| format!("cannot launch {opener}; open {url} manually"))?;
    Ok(())
}
