//! Argument-array Git mechanisms. Captures are byte-exact, bounded and finite.
use anyhow::{Context, Result, ensure};
use std::os::unix::process::CommandExt;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn run(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    execute("git", path, args)
}
pub fn text(path: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(run(path, args)?)?
        .trim_end_matches('\n')
        .into())
}
pub fn execute(program: &str, path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    execute_env(program, path, args, &[])
}
pub fn execute_env(
    program: &str,
    path: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<Vec<u8>> {
    ensure!(
        !crate::cancellation::cancelled(),
        "operation cancelled; reobserve before retry"
    );
    let mut child = Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .current_dir(path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .with_context(|| format!("cannot start {program}"))?;
    use std::os::fd::AsRawFd;
    let mut stdout = child.stdout.take().context("Git stdout missing")?;
    let mut stderr = child.stderr.take().context("Git stderr missing")?;
    for fd in [stdout.as_raw_fd(), stderr.as_raw_fd()] {
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    let mut out = Vec::new();
    let mut err = Vec::new();
    fn drain(input: &mut impl Read, output: &mut Vec<u8>, limit: usize) -> Result<()> {
        let mut buf = [0u8; 8192];
        for _ in 0..128 {
            match input.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    ensure!(
                        output.len() + n <= limit,
                        "Git output limit exceeded; narrow the selected group"
                    );
                    output.extend_from_slice(&buf[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    let result = loop {
        // Keep the child unreaped until its process group is cleaned up.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let observed = unsafe {
            libc::waitid(
                libc::P_PID,
                child.id(),
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if observed != 0 {
            break Err(std::io::Error::last_os_error().into());
        }
        if let Err(error) = drain(&mut stdout, &mut out, 1024 * 1024)
            .and_then(|_| drain(&mut stderr, &mut err, 65536))
        {
            break Err(error);
        }
        if unsafe { info.si_pid() } != 0 {
            break Ok(());
        }
        if crate::cancellation::cancelled() {
            break Err(anyhow::anyhow!(
                "operation cancelled; reobserve before retry"
            ));
        }
        if Instant::now() >= deadline {
            break Err(anyhow::anyhow!(
                "{program} timed out; reobserve before retry"
            ));
        }
        thread::sleep(Duration::from_millis(10));
    };
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let cleanup_deadline = Instant::now() + Duration::from_secs(2);
    while crate::ownership::exited(&child)?.is_none() {
        ensure!(
            Instant::now() < cleanup_deadline,
            crate::ownership::OwnershipLost::error(
                "Git cleanup deadline exceeded; inherited mutation leases remain held by surviving children"
            )
        );
        thread::sleep(Duration::from_millis(10));
    }
    let status = child.wait()?;
    result?;
    drain(&mut stdout, &mut out, 1024 * 1024)?;
    drain(&mut stderr, &mut err, 65536)?;
    ensure!(
        status.success(),
        "{program} failed: {}; inspect repository and retry explicitly",
        crate::logs::safe(&String::from_utf8_lossy(&err))
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_capture_preserves_nuls_and_rejects_truncation() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            execute("sh", dir.path(), &["-c", "printf 'one\\000two\\n'"]).unwrap(),
            b"one\0two\n"
        );
        assert!(execute("sh", dir.path(), &["-c", "head -c 1100000 /dev/zero"]).is_err());
    }
}

mod repository;
mod review;
pub use repository::Repository;
pub use review::{review, selected_tree, validate_selection};
pub(crate) fn body_file(body: &str) -> Result<tempfile::NamedTempFile> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(body.as_bytes())?;
    Ok(file)
}

mod files;
mod stash;
pub use files::{WorkingFile, Worktree, apply_files, worktree};

#[cfg(test)]
mod files_tests;
