//! The volume size and available space, from the same `df` sample.

use std::io;
use std::path::Path;
use std::process::Command;

use super::DiskSpace;

pub(super) fn awake_millis() -> i64 {
    clock_millis(libc::CLOCK_UPTIME_RAW)
}

pub(super) fn continuous_millis() -> i64 {
    clock_millis(libc::CLOCK_MONOTONIC_RAW)
}

fn clock_millis(clock: libc::clockid_t) -> i64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: Both callers pass a valid clock ID, and time is writable.
    let result = unsafe { libc::clock_gettime(clock, &raw mut time) };
    assert_eq!(result, 0, "cannot read monotonic clock {clock}");
    time.tv_sec * 1_000 + time.tv_nsec / 1_000_000
}

pub fn disk_space(path: &Path) -> io::Result<DiskSpace> {
    let output = Command::new("df").arg("-Pk").arg(path).output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    parse_df(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "cannot read df volume sizes"))
}

/// The bytes APFS says it could free immediately if this file were removed.
/// A volume that does not expose this attribute returns `None`.
pub fn private_file_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    // getattrlist packs attributes on four-byte boundaries, including the eight-byte off_t.
    #[repr(C)]
    struct Reply {
        len: u32,
        masks: [libc::attrgroup_t; 5],
        bytes: [u8; 8],
    }

    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut attrs = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: libc::ATTR_CMNEXT_PRIVATESIZE,
    };
    let mut reply = Reply {
        len: 0,
        masks: [0; 5],
        bytes: [0; 8],
    };
    // SAFETY: The path is NUL-terminated and both structures are writable for this call.
    let result = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut attrs).cast(),
            (&raw mut reply).cast(),
            size_of_val(&reply),
            libc::FSOPT_ATTR_CMN_EXTENDED | libc::FSOPT_NOFOLLOW,
        )
    };
    if result != 0
        || reply.len as usize != size_of::<Reply>()
        || reply.masks[4] & libc::ATTR_CMNEXT_PRIVATESIZE == 0
    {
        return None;
    }
    u64::try_from(i64::from_ne_bytes(reply.bytes)).ok()
}

/// When the machine last started, in milliseconds since the Unix epoch, from
/// `sysctl -n kern.boottime`.
pub fn booted_at_millis() -> io::Result<i64> {
    let output = Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.boottime"])
        .output()?;
    parse_boottime(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "cannot read kern.boottime"))
}

/// `{ sec = 1764000000, usec = 250000 } Tue Nov 25 ...` in milliseconds.
fn parse_boottime(text: &str) -> Option<i64> {
    let field = |name: &str| -> Option<i64> {
        let (_, rest) = text.split_once(&format!("{name} = "))?;
        rest.split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    Some(field("sec")? * 1000 + field("usec")? / 1000)
}

fn parse_df(text: &str) -> Option<DiskSpace> {
    let mut fields = text.lines().nth(1)?.split_whitespace();
    let kilobytes = |field: &str| field.parse::<u64>().ok()?.checked_mul(1024);
    let total = kilobytes(fields.nth(1)?)?;
    let available = kilobytes(fields.nth(1)?)?;
    Some(DiskSpace { total, available })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_boot_time_in_milliseconds() {
        assert_eq!(
            parse_boottime("{ sec = 1764000000, usec = 250000 } Tue Nov 25 06:40:00 2025\n"),
            Some(1_764_000_000_250)
        );
        assert_eq!(parse_boottime(""), None);
    }

    #[test]
    fn reads_total_and_available_from_the_same_volume() {
        let space = parse_df(
            "Filesystem 1024-blocks Used Available Capacity Mounted on
/dev/disk3s5 1000 800 150 85% /System/Volumes/Data",
        );
        assert_eq!(
            space,
            Some(DiskSpace {
                total: 1_024_000,
                available: 153_600
            })
        );
    }
}

mod volumes;

pub use volumes::{ApfsVolume, NativeVolumeSystem, VolumeSystem, mount_points};
