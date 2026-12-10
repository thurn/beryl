//! How long a launch took before the library started, which the library cannot see itself: it
//! measures its first frame from its own start.
//!
//! On the first launch of a downloaded app, macOS creates the process and then holds it while
//! Gatekeeper and `XProtect` check the bundle, so the process can wait tens of seconds before
//! `main` runs. `launch_wait_ms` is that wait: the time from the kernel creating the process to
//! `main`. `host_ms` is the host's own part: from `main` to starting the library, which covers
//! the launch guard, the library's validation and loading it. The host hands both to the first
//! client it starts through `VellumConfig`, and the library writes them with its first frame.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// When `main` ran, and how long the process had existed by then where the system says.
struct Launch {
    main: Instant,
    waited: Option<Duration>,
}

static LAUNCH: OnceLock<Launch> = OnceLock::new();
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Notes the time `main` ran. `main` calls it first.
pub fn record() {
    LAUNCH.get_or_init(|| Launch {
        main: Instant::now(),
        waited: process_age(),
    });
}

/// `(launch_wait_ms, host_ms)` for `VellumConfig`, the first time it is called, and `(0, 0)`
/// every time after, so that a client started by a swap reports no launch. Zero means unknown,
/// so a measured time is at least 1.
pub fn take() -> (u64, u64) {
    let Some(launch) = LAUNCH.get() else {
        return (0, 0);
    };
    if TAKEN.swap(true, Ordering::Relaxed) {
        return (0, 0);
    }
    let waited = launch.waited.map_or(0, milliseconds);
    (waited, milliseconds(launch.main.elapsed()))
}

/// Whole milliseconds, at least 1.
fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis())
        .unwrap_or(u64::MAX)
        .max(1)
}

/// How long ago the kernel created this process, by the wall clock.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn process_age() -> Option<Duration> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `info` is writable for `size` bytes, and `proc_pidinfo` writes at most that many.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return None;
    }
    // SAFETY: `proc_pidinfo` filled the whole struct.
    let info = unsafe { info.assume_init() };
    let created = std::time::SystemTime::UNIX_EPOCH
        + Duration::from_secs(info.pbi_start_tvsec)
        + Duration::from_micros(info.pbi_start_tvusec);
    std::time::SystemTime::now().duration_since(created).ok()
}

/// Other systems hold no launch for a check the way macOS does, so the host does not measure it.
#[cfg(not(target_os = "macos"))]
fn process_age() -> Option<Duration> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launch_is_handed_over_once() {
        record();
        let (waited, host) = take();
        assert!(host >= 1);
        if cfg!(target_os = "macos") {
            assert!(waited >= 1, "macOS says when the process was created");
        }
        assert_eq!(take(), (0, 0), "a swapped-in client reports no launch");
    }
}
