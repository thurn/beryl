//! What `occupants` does the same way on macOS and Linux: signals.

use std::io;
use std::thread;
use std::time::{Duration, Instant};

/// How often the processes are checked while they exit.
const POLL: Duration = Duration::from_millis(20);

/// Sends `SIGTERM` to each process, waits up to `grace` for `gone` to say each has exited and
/// sends `SIGKILL` to those still running. Returns the processes that needed `SIGKILL`.
pub(super) fn end(
    pids: &[u32],
    grace: Duration,
    gone: impl Fn(u32) -> bool,
) -> io::Result<Vec<u32>> {
    for &pid in pids {
        signal(pid, libc::SIGTERM)?;
    }
    let start = Instant::now();
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|&p| !gone(p)).collect();
        if left.is_empty() {
            return Ok(Vec::new());
        }
        if start.elapsed() >= grace {
            for &pid in &left {
                signal(pid, libc::SIGKILL)?;
            }
            return Ok(left);
        }
        thread::sleep(POLL);
    }
}

fn signal(pid: u32, signal: libc::c_int) -> io::Result<()> {
    let id = libc::pid_t::try_from(pid)
        .ok()
        .filter(|&id| id > 1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a process ID"))?;
    // SAFETY: `kill` only reads its integer arguments.
    if unsafe { libc::kill(id, signal) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        // The process exited since it was listed.
        Some(libc::ESRCH) => Ok(()),
        _ => Err(error),
    }
}
