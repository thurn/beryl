//! The Windows half of `system`: the size and free space of a disk from `GetDiskFreeSpaceExW`, the
//! installed memory from `GlobalMemoryStatusEx`, and the boot time from `GetTickCount64`.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GetSystemTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};

use super::DiskSpace;

pub(super) fn awake_millis() -> i64 {
    use windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTimePrecise;

    let mut ticks = 0;
    // SAFETY: The output pointer is valid. Each tick represents 100 ns of awake time.
    unsafe { QueryUnbiasedInterruptTimePrecise(&raw mut ticks) };
    (ticks / 10_000) as i64
}

pub(super) fn continuous_millis() -> i64 {
    use windows_sys::Win32::System::WindowsProgramming::QueryInterruptTimePrecise;

    let mut ticks = 0;
    // SAFETY: The output pointer is valid. Each tick represents 100 ns of elapsed time.
    unsafe { QueryInterruptTimePrecise(&raw mut ticks) };
    (ticks / 10_000) as i64
}

/// The volume's size and the bytes the current user can still write.
pub fn disk_space(path: &Path) -> io::Result<DiskSpace> {
    let name: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut total = 0;
    let mut available = 0;
    // SAFETY: `name` is NUL-terminated and outlives the call. Both output counts
    // are writable and the unneeded count is null, which the call accepts.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            &raw mut available,
            &raw mut total,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(DiskSpace { total, available })
}

/// Local drive roots, including mounted Dev Drives with assigned letters.
pub fn mount_points() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};

    // SAFETY: GetLogicalDrives takes no arguments.
    let drives = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|&index| drives & (1 << index) != 0)
        .filter_map(|index| {
            let letter = b'A' + index;
            let name = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
            // SAFETY: name is NUL-terminated and lives through the call. DRIVE_FIXED is 3.
            (unsafe { GetDriveTypeW(name.as_ptr()) } == 3)
                .then(|| PathBuf::from(format!("{}:\\", char::from(letter))))
        })
        .collect()
}

/// When the machine last started, in milliseconds since the Unix epoch: now less the
/// milliseconds `GetTickCount64` says have passed since it started.
pub fn booted_at_millis() -> io::Result<i64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    // SAFETY: GetTickCount64 takes no arguments and cannot fail.
    let up = unsafe { GetTickCount64() };
    Ok(now.as_millis() as i64 - up as i64)
}

/// The machine's physical memory in bytes.
pub fn total_memory_bytes() -> io::Result<u64> {
    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).expect("a small record"),
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `status` is a valid record whose `dwLength` gives its size, as the call needs.
    if unsafe { GlobalMemoryStatusEx(&raw mut status) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(status.ullTotalPhys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_temporary_directory_has_free_space_and_the_machine_has_memory() {
        let space = disk_space(&ignite_core::test_files::temp_dir()).unwrap();
        assert!(space.available > 0 && space.total >= space.available);
        assert!(total_memory_bytes().unwrap() > 1 << 30);
        assert!(booted_at_millis().unwrap() > 1_600_000_000_000);
    }
}

/// The local time's offset from UTC now, in minutes east of UTC: the local clock's reading
/// minus the UTC clock's, rounded to the minute.
pub fn local_offset_minutes() -> i32 {
    let mut local = SYSTEMTIME::default();
    let mut utc = SYSTEMTIME::default();
    // SAFETY: each call only writes the `SYSTEMTIME` it is given, which lives on this frame.
    unsafe {
        GetSystemTime(&raw mut utc);
        GetLocalTime(&raw mut local);
    }
    let seconds = |time: &SYSTEMTIME| -> Option<f64> {
        let text = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond
        );
        ignite_core::time::Timestamp::parse(&text)
            .ok()
            .map(|at| at.millis() as f64 / 1000.0)
    };
    match (seconds(&local), seconds(&utc)) {
        (Some(local), Some(utc)) => ((local - utc) / 60.0).round() as i32,
        _ => 0,
    }
}
