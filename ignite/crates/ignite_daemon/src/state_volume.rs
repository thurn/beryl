//! The volume that holds the Ignite home (the hub's database, the daemon's databases, `runs/`
//! and `actions/`), which can be a different volume from the one that holds the build trees.
//!
//! On 2026-12-11 at about 6:30 AM Pacific the hub on jarvis answered every write with `database
//! or disk is full`, so no landing could take the staging lease. jarvis's Ignite home is on a
//! volume with an 80 GB quota that was full, while its machine snapshot reported 82 GiB free,
//! which was the trees' volume. The daemon now sends the state volume's free space beside the
//! trees' and the reporter files a fault when it runs low.

use std::path::Path;

use ignite_core::capacity::BYTES_PER_GIB;
use ignite_os::system::DiskSpace;

/// A state volume with less than this much available is low, whatever its size.
pub(crate) const LOW_FLOOR_BYTES: u64 = 5 * BYTES_PER_GIB;

/// Whether the volume is low: under 10% available, or under [`LOW_FLOOR_BYTES`], whichever is
/// larger. A volume that reports no size counts as low. `ignite doctor` and the reporter's
/// fault share this measure.
pub(crate) fn is_low(space: DiskSpace) -> bool {
    space.total == 0
        || u128::from(space.available) * 10 < u128::from(space.total)
        || space.available < LOW_FLOOR_BYTES
}

/// Bytes available on the volume of `home`, when `trees` is on a different volume. When both
/// share one, the trees' figure already says it.
pub(crate) fn free_bytes_if_separate(
    home: &Path,
    trees: &Path,
    space: impl Fn(&Path) -> Option<DiskSpace>,
) -> Option<u64> {
    if same_volume(home, trees) {
        return None;
    }
    space(home).map(|space| space.available)
}

/// [`free_bytes_if_separate`] measured on this machine.
pub(crate) fn measure(home: &Path, trees: &Path) -> Option<u64> {
    free_bytes_if_separate(home, trees, |path| ignite_os::system::disk_space(path).ok())
}

#[cfg(unix)]
fn same_volume(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    // The trees' folder may not exist yet, so compare the volume of its nearest folder.
    let device = |path: &Path| {
        path.ancestors()
            .find_map(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.dev())
    };
    device(a).zip(device(b)).is_some_and(|(a, b)| a == b)
}

#[cfg(not(unix))]
fn same_volume(_: &Path, _: &Path) -> bool {
    false
}

/// The entries directly under `home` with the most bytes under them, largest first, so that a
/// ticket about a full volume starts from the cause. Symbolic links are not followed.
pub(crate) fn largest_entries(home: &Path, count: usize) -> Vec<(String, u64)> {
    let Ok(entries) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    let mut sizes: Vec<(String, u64)> = entries
        .filter_map(Result::ok)
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                tree_bytes(&entry.path()),
            )
        })
        .collect();
    sizes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    sizes.truncate(count);
    sizes
}

fn tree_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| tree_bytes(&entry.path()))
            .sum()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(total_gib: u64, available_bytes: u64) -> DiskSpace {
        DiskSpace {
            total: total_gib * BYTES_PER_GIB,
            available: available_bytes,
        }
    }

    #[test]
    fn low_is_the_larger_of_ten_percent_and_five_gib() {
        // jarvis on 2026-12-11: an 80 GB quota with 100 MiB available.
        assert!(is_low(space(80, 100 << 20)));
        // 10% of 100 GiB is 10 GiB, which is larger than the floor.
        assert!(is_low(space(100, 10 * BYTES_PER_GIB - 1)));
        assert!(!is_low(space(100, 10 * BYTES_PER_GIB)));
        // 10% of 20 GiB is 2 GiB, so the 5 GiB floor decides.
        assert!(is_low(space(20, 5 * BYTES_PER_GIB - 1)));
        assert!(!is_low(space(20, 5 * BYTES_PER_GIB)));
        assert!(is_low(DiskSpace {
            total: 0,
            available: 0
        }));
    }

    #[test]
    fn the_largest_entries_are_listed_biggest_first() {
        let home = ignite_core::test_files::temp_dir()
            .join(format!("ignite-state-volume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("runs/a")).unwrap();
        std::fs::create_dir_all(home.join("hub")).unwrap();
        std::fs::write(home.join("runs/a/log"), vec![0; 300]).unwrap();
        std::fs::write(home.join("hub/hub.db"), vec![0; 200]).unwrap();
        std::fs::write(home.join("daemon.db"), vec![0; 100]).unwrap();
        let sizes = largest_entries(&home, 2);
        assert_eq!(sizes, [("runs".to_owned(), 300), ("hub".to_owned(), 200)]);
    }
}
