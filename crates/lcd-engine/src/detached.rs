//! Detached process handoff. Knows no application commands or completion policy.
use anyhow::{Context, Result};
use std::os::unix::process::CommandExt;
use std::{
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
};
pub struct DetachedChild(Option<Child>);
impl DetachedChild {
    pub fn exited(&mut self) -> Result<Option<String>> {
        Ok(self
            .0
            .as_mut()
            .context("missing worker handle")?
            .try_wait()?
            .map(|s| s.to_string()))
    }
}
impl Drop for DetachedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}
pub fn spawn(
    executable: &Path,
    args: &[OsString],
    source: &[u8],
    diagnostic: &Path,
) -> Result<DetachedChild> {
    let log = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(diagnostic)?;
    let mut command = Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(log);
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
        .write_all(source);
    if let Err(error) = handoff {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    Ok(DetachedChild(Some(child)))
}
