//! Process identity is retained by unreaped direct children, never restored from PIDs.
use anyhow::Result;
use std::process::Child;

// WNOWAIT preserves the child identity (including a zombie) until group cleanup finishes.
// A numeric PID cannot be recycled while this direct child remains unreaped.
pub fn exited(child: &Child) -> std::io::Result<Option<std::process::ExitStatus>> {
    use std::os::unix::process::ExitStatusExt;
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            child.id(),
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if unsafe { info.si_pid() } == 0 {
        return Ok(None);
    }
    let status = unsafe { info.si_status() };
    Ok(Some(std::process::ExitStatus::from_raw(
        if info.si_code == libc::CLD_EXITED {
            status << 8
        } else {
            status
        },
    )))
}

pub fn signal_owned(child: &Child, signal: i32) -> Result<()> {
    if unsafe { libc::kill(-(child.id() as i32), signal) } == -1 {
        let error = std::io::Error::last_os_error();
        // Darwin counts zombies in the group but has no signalable member, returning EPERM.
        // Only accept that case after independent inspection; genuine permission failures stay errors.
        #[cfg(target_os = "macos")]
        if error.raw_os_error() == Some(libc::EPERM)
            && exited(child)?.is_some()
            && group_finished(child.id())
        {
            return Ok(());
        }
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(OwnershipLost::error(format!(
                "signal failed: {error}; preserve leases and inspect manually"
            )));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn group_finished(leader: u32) -> bool {
    let mut pids = [0i32; 4096];
    // libproc returns a PID count, and maps syscall failure to zero with errno set.
    unsafe {
        *libc::__error() = 0;
    }
    let count = unsafe {
        libc::proc_listpgrppids(
            leader as i32,
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(&pids) as i32,
        )
    };
    if count < 0
        || count as usize >= pids.len()
        || (count == 0 && std::io::Error::last_os_error().raw_os_error() != Some(0))
    {
        return false;
    }
    for pid in pids.into_iter().take(count as usize) {
        if pid == 0 || pid == leader as i32 {
            continue;
        } // leader is proven exited and remains unreaped
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of_val(&info) as i32;
        let read = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                (&mut info as *mut libc::proc_bsdinfo).cast(),
                size,
            )
        };
        if read != size || info.pbi_status != libc::SZOMB {
            return false;
        }
    }
    true
}

/// Signals and recovery decisions use this type, never diagnostic text.
#[derive(Debug)]
pub struct OwnershipLost;
impl std::fmt::Display for OwnershipLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ownership unknown")
    }
}
impl std::error::Error for OwnershipLost {}
impl OwnershipLost {
    pub fn error(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self).context(message.into())
    }
}
