//! Memory headroom within the process's visible cgroup v2 hierarchy.

use std::fs;
use std::path::{Component, Path, PathBuf};

const MIB: u64 = 1024 * 1024;

pub(super) fn available_mb(host_kib: u64) -> u64 {
    let headroom = fs::read_to_string("/proc/self/cgroup")
        .ok()
        .zip(fs::read_to_string("/proc/self/mountinfo").ok())
        .and_then(|(cgroup, mounts)| {
            headroom_bytes(&cgroup, &mounts, |path| fs::read_to_string(path).ok())
        });
    headroom.map_or(host_kib / 1024, |bytes| (bytes / MIB).min(host_kib / 1024))
}

fn headroom_bytes(
    cgroup: &str,
    mounts: &str,
    read: impl Fn(&Path) -> Option<String>,
) -> Option<u64> {
    let group = absolute_path(cgroup.lines().find_map(|line| line.strip_prefix("0::"))?)?;

    // A mount may expose only a subtree. Visit every applicable mount so a subtree
    // mount cannot hide a tighter ancestor that is visible through another mount.
    mounts
        .lines()
        .filter_map(cgroup_mount)
        .filter_map(|(root, mount)| {
            let relative = group.strip_prefix(root).ok()?;
            let leaf = mount.join(relative);
            leaf.ancestors()
                .take_while(|directory| directory.starts_with(&mount))
                .filter_map(|directory| group_headroom(directory, &read))
                .min()
        })
        .min()
}

fn cgroup_mount(line: &str) -> Option<(PathBuf, PathBuf)> {
    let (fields, filesystem) = line.split_once(" - ")?;
    if filesystem.split_whitespace().next()? != "cgroup2" {
        return None;
    }
    let mut fields = fields.split_whitespace().skip(3);
    let root = mount_path(fields.next()?)?;
    let mount = mount_path(fields.next()?)?;
    Some((root, mount))
}

fn mount_path(field: &str) -> Option<PathBuf> {
    // mountinfo escapes whitespace and backslashes in path fields. Decode backslashes
    // last so a literal escape sequence in a path is only interpreted once.
    absolute_path(
        &field
            .replace(r"\040", " ")
            .replace(r"\011", "\t")
            .replace(r"\012", "\n")
            .replace(r"\134", "\\"),
    )
    .map(Path::to_path_buf)
}

fn absolute_path(path: &str) -> Option<&Path> {
    let path = Path::new(path);
    // Procfs can report paths outside the namespace root using '..'.
    (path.is_absolute() && !path.components().any(|part| part == Component::ParentDir))
        .then_some(path)
}

fn group_headroom(directory: &Path, read: &impl Fn(&Path) -> Option<String>) -> Option<u64> {
    // An unlimited "max" or an unreadable limit contributes no bound at this level.
    let limit: u64 = read(&directory.join("memory.max"))?.trim().parse().ok()?;
    let current: u64 = read(&directory.join("memory.current"))?
        .trim()
        .parse()
        .ok()?;
    let inactive_file = read(&directory.join("memory.stat"))
        .and_then(|stat| {
            stat.lines()
                .find_map(|line| line.strip_prefix("inactive_file "))?
                .trim()
                .parse()
                .ok()
        })
        .unwrap_or(0);
    Some(limit.saturating_sub(current.saturating_sub(inactive_file)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: &str = "5:memory:/legacy\n0::/system.slice/ignite.service\n";
    const MOUNTS: &str = "37 30 0:34 / /sys/fs/cgroup rw - cgroup2 cgroup rw\n";
    const SERVICE_MAX: &str = "/sys/fs/cgroup/system.slice/ignite.service/memory.max";
    const SERVICE_CURRENT: &str = "/sys/fs/cgroup/system.slice/ignite.service/memory.current";
    const SERVICE_STAT: &str = "/sys/fs/cgroup/system.slice/ignite.service/memory.stat";
    const SLICE_MAX: &str = "/sys/fs/cgroup/system.slice/memory.max";
    const SLICE_CURRENT: &str = "/sys/fs/cgroup/system.slice/memory.current";

    fn fixture(group: &str, mounts: &str, files: &[(&str, &str)]) -> Option<u64> {
        headroom_bytes(group, mounts, |path| {
            files
                .iter()
                .find(|(name, _)| path == Path::new(name))
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn reads_a_finite_service_limit() {
        let files = [(SERVICE_MAX, "26000\n"), (SERVICE_CURRENT, "23000\n")];
        assert_eq!(fixture(GROUP, MOUNTS, &files), Some(3000));
    }

    #[test]
    fn uses_the_tightest_visible_ancestor() {
        let files = [
            (SERVICE_MAX, "26000"),
            (SERVICE_CURRENT, "23000"),
            (SLICE_MAX, "30000"),
            (SLICE_CURRENT, "29000"),
        ];
        assert_eq!(fixture(GROUP, MOUNTS, &files), Some(1000));
        assert_eq!(fixture(GROUP, MOUNTS, &files[2..]), Some(1000));
    }

    #[test]
    fn ignores_unlimited_and_unavailable_metrics() {
        let files = [(SERVICE_MAX, "max"), (SLICE_MAX, "30000")];
        assert_eq!(fixture(GROUP, MOUNTS, &files), None);
        assert_eq!(fixture(GROUP, "", &files), None);
        assert_eq!(fixture("5:memory:/legacy\n", MOUNTS, &files), None);
    }

    #[test]
    fn counts_inactive_file_cache_as_reclaimable() {
        let files = [
            (SERVICE_MAX, "26000"),
            (SERVICE_CURRENT, "27000"),
            (SERVICE_STAT, "file 8000\ninactive_file 4000\n"),
        ];
        assert_eq!(fixture(GROUP, MOUNTS, &files), Some(3000));
        assert_eq!(fixture(GROUP, MOUNTS, &files[..2]), Some(0));
    }

    #[test]
    fn resolves_subtree_mounts_with_escaped_paths() {
        let mounts = "37 30 0:34 /system.slice /run/service\\040groups rw - cgroup2 cgroup rw\n";
        let files = [
            ("/run/service groups/ignite.service/memory.max", "max"),
            ("/run/service groups/memory.max", "30000"),
            ("/run/service groups/memory.current", "29000"),
            ("/run/memory.max", "1"),
            ("/run/memory.current", "1"),
        ];
        assert_eq!(fixture(GROUP, mounts, &files), Some(1000));
    }
}
