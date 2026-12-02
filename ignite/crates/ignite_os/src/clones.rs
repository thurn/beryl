//! Filesystem support for cloning build output directories.

use std::io;
use std::path::Path;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

pub trait Clones {
    /// Whether `std::fs::copy` to a file beside `path` clones the source's blocks instead of
    /// writing them again, so that copying a tree's build costs seconds and almost no disk.
    fn copies_are_clones(&self, path: &Path) -> bool;

    /// Clones the directory `from`, with everything under it, to `to`, which must not exist,
    /// each file keeping its modification time and mode and, where the file system can, sharing
    /// its blocks with its source. A symbolic link is cloned as a link. On macOS this is one
    /// `clonefile` call: copying a 72,000-file Cargo target directory file by file took minutes
    /// under load; the call took 7 s on 2026-11-19. On Linux each file is cloned with
    /// `ioctl(FICLONE)` or, on a file system without it, copied. Fails with whatever the file
    /// system says when an entry changes under it, after which `to` may hold part of the copy.
    fn clone_tree(&self, from: &Path, to: &Path) -> io::Result<()>;
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;

    use super::*;
    use crate::Native;

    /// A cloned directory holds every file under it with its content, modification time and
    /// mode, and its links as links.
    #[test]
    fn a_cloned_tree_keeps_each_files_time_mode_and_links() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::time::{Duration, SystemTime};
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-clone-tree-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let from = dir.join("from");
        fs::create_dir_all(from.join("deep/er")).unwrap();
        let file = from.join("deep/er/lib.rlib");
        fs::write(&file, "compiled").unwrap();
        let earlier = SystemTime::now() - Duration::from_hours(24);
        fs::File::open(&file)
            .unwrap()
            .set_modified(earlier)
            .unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        std::os::unix::fs::symlink("er/lib.rlib", from.join("deep/link")).unwrap();

        Native.clone_tree(&from, &dir.join("to")).unwrap();

        let copy = dir.join("to/deep/er/lib.rlib");
        let meta = fs::metadata(&copy).unwrap();
        assert_eq!(fs::read_to_string(&copy).unwrap(), "compiled");
        assert_eq!(meta.modified().unwrap(), earlier);
        assert_eq!(meta.permissions().mode() & 0o777, 0o444);
        let link = dir.join("to/deep/link");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("er/lib.rlib"));
        assert!(
            Native.clone_tree(&from, &dir.join("to")).is_err(),
            "the target must not exist"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
