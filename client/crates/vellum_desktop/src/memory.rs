//! The host process's resident memory, which the swap measurement samples after completed
//! swaps (`test-hooks` builds only).

/// The bytes of this process that are in physical memory now, or `None` when this system gives
/// no reading.
#[cfg(target_os = "linux")]
pub fn resident_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kilobytes * 1024)
}

/// The bytes of this process that are in physical memory now, from `ps`, which reports them in
/// kilobytes.
#[cfg(target_os = "macos")]
pub fn resident_bytes() -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let kilobytes: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .ok()?;
    Some(kilobytes * 1024)
}

/// The working set of this process: the bytes of it in physical memory now.
#[cfg(windows)]
#[expect(unsafe_code, reason = "reading this process's memory counters")]
pub fn resident_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        PageFaultCount: 0,
        PeakWorkingSetSize: 0,
        WorkingSetSize: 0,
        QuotaPeakPagedPoolUsage: 0,
        QuotaPagedPoolUsage: 0,
        QuotaPeakNonPagedPoolUsage: 0,
        QuotaNonPagedPoolUsage: 0,
        PagefileUsage: 0,
        PeakPagefileUsage: 0,
    };
    // SAFETY: `counters` is a valid `PROCESS_MEMORY_COUNTERS` whose `cb` is its size, and the
    // pseudo-handle from `GetCurrentProcess` needs no closing.
    let read = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    (read != 0).then_some(counters.WorkingSetSize as u64)
}

/// No reading on other systems.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn resident_bytes() -> Option<u64> {
    None
}
