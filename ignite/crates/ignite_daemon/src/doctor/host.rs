//! Facts about the running machine that `ignite doctor` and `ignite status` read from the
//! operating system.

use std::path::{Path, PathBuf};
use std::process::Command;

use ignite_os::hostcpu::HostCpu;

/// Facts about the machine that need the operating system.
pub trait Host {
    fn hostname(&self) -> String;
    fn cores(&self) -> u32;
    fn physical_cores(&self) -> u32 {
        self.cores()
    }
    fn memory_mb(&self) -> u64;
    /// Gigabytes free on the disk that holds `path`.
    fn disk_free_gb(&self, path: &Path) -> Option<u64>;
    /// Size of the volume and bytes available to the daemon.
    fn disk_space(&self, _path: &Path) -> Option<ignite_os::system::DiskSpace> {
        None
    }
    /// Where the program called `name` is found on the search path.
    fn tool_path(&self, name: &str) -> Option<PathBuf>;
    fn path_exists(&self, path: &Path) -> bool;
}

/// The running machine.
pub struct NativeHost;

pub(crate) fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

impl Host for NativeHost {
    /// The short hostname in lower case, the way `ignite.toml` names machines: macOS reports
    /// the computer name's case, such as `JARVIS`.
    ///
    /// Windows's `hostname` takes no `-s`, and the computer name is in `COMPUTERNAME` in upper
    /// case, such as `CYGNUS`. Linux reads `/proc/sys/kernel/hostname`.
    fn hostname(&self) -> String {
        if cfg!(windows) {
            return std::env::var("COMPUTERNAME")
                .unwrap_or_default()
                .to_lowercase();
        }
        // A minimal Linux container may have no `hostname` program, so read the kernel's name.
        #[cfg(target_os = "linux")]
        let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
        #[cfg(not(target_os = "linux"))]
        let name = command_output("hostname", &["-s"]);
        // The kernel's name may be fully qualified; the short name is what comes before a dot.
        let name = name.unwrap_or_default();
        name.trim()
            .split('.')
            .next()
            .unwrap_or_default()
            .to_lowercase()
    }

    fn cores(&self) -> u32 {
        ignite_os::Native.cores()
    }

    fn physical_cores(&self) -> u32 {
        ignite_os::Native.physical_cores()
    }

    fn memory_mb(&self) -> u64 {
        #[cfg(any(windows, target_os = "linux"))]
        let bytes = ignite_os::system::total_memory_bytes().ok();
        #[cfg(target_os = "macos")]
        let bytes = command_output("sysctl", &["-n", "hw.memsize"])
            .and_then(|text| text.parse::<u64>().ok());
        bytes.map_or(0, |bytes| bytes / (1024 * 1024))
    }

    fn disk_free_gb(&self, path: &Path) -> Option<u64> {
        ignite_os::system::disk_free_bytes(path)
            .ok()
            .map(|bytes| bytes / ignite_core::capacity::BYTES_PER_GIB)
    }

    fn disk_space(&self, path: &Path) -> Option<ignite_os::system::DiskSpace> {
        ignite_os::system::disk_space(path).ok()
    }

    fn tool_path(&self, name: &str) -> Option<PathBuf> {
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
        // A login service starts with a short `PATH`, so also look where the usual installers put
        // tools.
        if let Some(home) = ignite_core::config::home_dir(|name| std::env::var_os(name)) {
            dirs.push(home.join(".cargo").join("bin"));
        }
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        // A Windows program's file ends in `.exe`, which its name on a command line leaves out.
        let file = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        dirs.into_iter()
            .map(|dir| dir.join(&file))
            .find(|p| p.is_file())
    }

    fn path_exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Reports the volume that holds the daemon's state independently of the build trees.
pub(super) fn state_disk_finding(host: &dyn Host, home: &Path) -> super::Finding {
    let Some(space) = host.disk_space(home) else {
        return super::Finding::warning(
            "state disk",
            format!(
                "cannot read available space and capacity for {}.",
                home.display()
            ),
            "check that the volume holding Ignite's home is mounted and accessible",
        );
    };
    let gib = ignite_core::capacity::BYTES_PER_GIB as f64;
    let text = format!(
        "{:.1} GiB available of {:.1} GiB ({}).",
        space.available as f64 / gib,
        space.total as f64 / gib,
        home.display()
    );
    if space.total == 0 || u128::from(space.available) * 10 < u128::from(space.total) {
        super::Finding::warning(
            "state disk",
            text,
            "free space on the volume holding Ignite's home",
        )
    } else {
        super::Finding::ok("state disk", text)
    }
}

/// A problem on the machine that serves the hub, when the hub's upkeep found too little space on
/// its volume for the hourly snapshot within the last hour. The snapshot's space check trips
/// hours before SQLite's writes fail with `database or disk is full`, so this is the early sign.
/// `hub_dir` is the hub's directory in Ignite's home; on any other machine it holds no record.
pub(super) fn hub_space_finding(
    hub_dir: &Path,
    now: ignite_core::time::Timestamp,
) -> Option<super::Finding> {
    let reason = ignite_hub::upkeep::reclaim::shortfall(hub_dir, now)?;
    Some(super::Finding::problem(
        "hub disk",
        format!(
            "the hub's volume is short of space and upkeep is deleting old results, efficiency \
             rows and build artifacts to free it: {reason}."
        ),
        "free space on the volume holding the hub's directory before the hub's database writes \
         start to fail",
    ))
}

/// Warn when the volume holding the temporary folder has less than this many bytes available.
/// Tests and many tools write there, and a seed-pack unpack alone needs a 4 GB margin.
const TEMP_DISK_FLOOR: u64 = 10 * ignite_core::capacity::BYTES_PER_GB;

/// Reports the volume that holds the temporary folder (`TMPDIR` on macOS). It can be a
/// different volume from the trees and the state, and when it fills, every gate fails in
/// tests that write there while the tree and state findings stay healthy.
pub(super) fn temp_disk_finding(host: &dyn Host, temp: &Path) -> super::Finding {
    let Some(space) = host.disk_space(temp) else {
        return super::Finding::warning(
            "temp disk",
            format!("cannot read available space for {}.", temp.display()),
            "check that the temporary folder exists and is accessible",
        );
    };
    let gb = ignite_core::capacity::BYTES_PER_GB;
    let text = format!(
        "{} GB available of {} GB ({}).",
        space.available / gb,
        space.total / gb,
        temp.display()
    );
    if space.available < TEMP_DISK_FLOOR {
        super::Finding::warning(
            "temp disk",
            text,
            "free space on the volume holding the temporary folder",
        )
    } else {
        super::Finding::ok("temp disk", text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host whose every volume has `available` of 1000 GB, or no readable size.
    struct Volume(Option<u64>);

    impl Host for Volume {
        fn hostname(&self) -> String {
            "testbox".to_owned()
        }
        fn cores(&self) -> u32 {
            8
        }
        fn memory_mb(&self) -> u64 {
            16384
        }
        fn disk_free_gb(&self, _path: &Path) -> Option<u64> {
            None
        }
        fn disk_space(&self, _path: &Path) -> Option<ignite_os::system::DiskSpace> {
            let gb = ignite_core::capacity::BYTES_PER_GB;
            self.0.map(|available| ignite_os::system::DiskSpace {
                total: 1000 * gb,
                available: available * gb,
            })
        }
        fn tool_path(&self, _name: &str) -> Option<PathBuf> {
            None
        }
        fn path_exists(&self, _path: &Path) -> bool {
            true
        }
    }

    #[test]
    fn a_recent_space_shortfall_on_the_hub_is_a_problem() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-doctor-hub-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let at = ignite_core::time::Timestamp::parse("2026-12-11T10:00:00Z").unwrap();
        assert!(hub_space_finding(&dir, at).is_none());
        ignite_hub::upkeep::reclaim::mark(&dir, at, "cannot snapshot: 6 bytes required").unwrap();

        let found = hub_space_finding(&dir, at.plus_seconds(60.0)).unwrap();
        assert!(!found.ok && !found.warning, "{found:?}");
        assert!(found.text.contains("6 bytes required"), "{found:?}");
        // A record no upkeep pass has rewritten for an hour is not from a running hub.
        assert!(hub_space_finding(&dir, at.plus_seconds(3_700.0)).is_none());
        ignite_hub::upkeep::reclaim::clear(&dir).unwrap();
        assert!(hub_space_finding(&dir, at.plus_seconds(60.0)).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_nearly_full_temporary_volume_warns() {
        let temp = Path::new("/tmp");
        let full = temp_disk_finding(&Volume(Some(3)), temp);
        assert!(
            full.warning && full.text.contains("3 GB available of 1000 GB"),
            "{full:?}"
        );
        let roomy = temp_disk_finding(&Volume(Some(65)), temp);
        assert!(roomy.ok && !roomy.warning, "{roomy:?}");
        let unknown = temp_disk_finding(&Volume(None), temp);
        assert!(
            unknown.warning && unknown.text.contains("cannot read"),
            "{unknown:?}"
        );
    }
}
