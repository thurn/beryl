//! Measurements from players' machines: the time from process start to the first presented frame,
//! how long a desktop launch took before the library started ([`Launch`]), the peak resident
//! memory, and each game's frame and AI decision times ([`GameMeasures`]).
//! `app/timing.rs` writes them to the journal in the shape the telemetry events use
//! (`first_frame_ms`, `peak_memory_bytes`, and the `GameMeasures` fields).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

mod measures;
pub use measures::{FrameTimes, GameMeasures, Measures, Percentiles, percentiles_of};

use crate::app::telemetry::process_started;

static FIRST_FRAME_TAKEN: AtomicBool = AtomicBool::new(false);

/// How long the desktop host's launch took before it started the library, which the first
/// frame's time (measured from the library's own start) leaves out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// From the kernel creating the process to the host's `main`. On macOS this includes
    /// Gatekeeper's checks on the first launch of a downloaded app.
    pub launch_wait_ms: Option<u64>,
    /// From the host's `main` to starting the library: the launch guard, the library's
    /// validation and loading it.
    pub host_ms: Option<u64>,
}

static LAUNCH: OnceLock<Launch> = OnceLock::new();

/// Keeps the host's launch times from `VellumConfig`, where 0 means the host did not say. Only
/// the first call counts.
pub fn set_launch(launch_wait_ms: u64, host_ms: u64) {
    let known = |ms: u64| (ms != 0).then_some(ms);
    let _ = LAUNCH.set(Launch {
        launch_wait_ms: known(launch_wait_ms),
        host_ms: known(host_ms),
    });
}

/// The host's launch times, each `None` where no host gave it (a phone, the developer's binary,
/// or a client started by a swap).
pub fn launch() -> Launch {
    LAUNCH.get().copied().unwrap_or_default()
}

/// The milliseconds from the process start (`app::telemetry::process_started`, which `main` and
/// the phone library's entry points call first) to now, the first time it is called, and `None`
/// every time after. The feed calls it when the first frame is presented.
pub fn first_frame_ms() -> Option<u64> {
    take_first_frame_ms(&FIRST_FRAME_TAKEN)
}

fn take_first_frame_ms(taken: &AtomicBool) -> Option<u64> {
    if taken.swap(true, Ordering::Relaxed) {
        return None;
    }
    let ms = process_started().elapsed().as_millis();
    Some(u64::try_from(ms).unwrap_or(u64::MAX))
}

/// The most resident memory this process has used so far, in bytes, or `None` where the system
/// does not say.
pub fn peak_memory_bytes() -> Option<u64> {
    peak()
}

#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
fn peak() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is a valid, writable `rusage`, and `getrusage` fills it when it returns 0.
    let usage = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        usage.assume_init()
    };
    // `ru_maxrss` is in bytes on Apple platforms.
    u64::try_from(usage.ru_maxrss).ok()
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn peak() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    kilobytes_of_peak(&status)?.checked_mul(1024)
}

/// The `VmHWM` line's kilobytes in the text of `/proc/self/status`.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn kilobytes_of_peak(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    line.split_whitespace().next()?.parse().ok()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn peak() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `counters` is writable and `cb` is its size; the pseudo handle needs no closing.
    let read = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    (read != 0).then_some(counters.PeakWorkingSetSize as u64)
}

#[cfg(not(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    windows
)))]
fn peak() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_is_returned_once_from_the_first_start() {
        let first = process_started();
        assert_eq!(process_started(), first);
        // Tests that present a frame can take the process-wide measurement in parallel.
        let taken = AtomicBool::new(false);
        assert!(take_first_frame_ms(&taken).is_some());
        assert_eq!(take_first_frame_ms(&taken), None);
    }

    #[test]
    fn the_peak_line_is_read_in_kilobytes() {
        assert_eq!(
            kilobytes_of_peak("VmPeak: 9 kB\nVmHWM:\t  1234 kB\n"),
            Some(1234)
        );
        assert_eq!(kilobytes_of_peak("VmPeak: 9 kB\n"), None);
    }

    #[cfg(any(target_vendor = "apple", windows))]
    #[test]
    fn peak_memory_is_readable_and_does_not_fall_after_a_large_allocation() {
        let before = peak_memory_bytes().expect("the peak is readable");
        assert!(before >= 1 << 20);
        let mut big = vec![0u8; 64 << 20];
        for byte in big.iter_mut().step_by(4096) {
            *byte = 1;
        }
        let after = peak_memory_bytes().unwrap();
        assert!(after >= before);
        assert_eq!(std::hint::black_box(&big)[4096], 1);
    }
}
