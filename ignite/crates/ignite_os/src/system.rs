//! Disk space for the volume that holds a path, when the machine last started, the local time's
//! offset from UTC, and system facts that Windows reports through system calls.

use std::io;
use std::path::Path;

use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(windows)]
use windows as native;

#[cfg(target_os = "linux")]
pub use linux::total_memory_bytes;
#[cfg(target_os = "macos")]
pub use macos::{ApfsVolume, NativeVolumeSystem, VolumeSystem, mount_points, private_file_bytes};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub use native::{booted_at_millis, disk_space};
#[cfg(unix)]
pub use unix::local_offset_minutes;
#[cfg(windows)]
pub use windows::{
    booted_at_millis, disk_space, local_offset_minutes, mount_points, total_memory_bytes,
};

/// A monotonic clock for in-process elapsed time. Its readings exclude host sleep and
/// hibernation and have no correspondence to calendar dates.
pub struct AwakeClock;

impl Clock for AwakeClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(native::awake_millis())
    }
}

/// A monotonic clock for elapsed time, including host sleep and hibernation.
pub struct ContinuousClock;

impl Clock for ContinuousClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(native::continuous_millis())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskSpace {
    pub total: u64,
    /// Bytes the current user can still write.
    pub available: u64,
}

pub fn disk_free_bytes(path: &Path) -> io::Result<u64> {
    disk_space(path).map(|space| space.available)
}

#[cfg(target_os = "linux")]
pub fn mount_points() -> Vec<std::path::PathBuf> {
    Vec::new()
}
