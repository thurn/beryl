//! Clone a directory on Linux with `ioctl(FICLONE)`, which makes a file share its blocks with
//! another on a file system that can (Btrfs, XFS with reflinks, and others), and copy the bytes
//! where it cannot.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use super::Clones;
use crate::Native;

/// The `FICLONE` request, `_IOW(0x94, 9, int)` from `<linux/fs.h>`, which `libc` does not define
/// for every architecture.
const FICLONE: libc::c_ulong = 0x4004_9409;

impl Clones for Native {
    /// Makes a file beside `path` and clones it to a second one: whether that works is whether
    /// the file system under `path` shares blocks. `std::fs::copy` shares them there too
    /// (`copy_file_range` clones on Btrfs and XFS).
    fn copies_are_clones(&self, path: &Path) -> bool {
        let dir = if path.is_dir() {
            Some(path)
        } else {
            path.parent()
        };
        let Some(dir) = dir.filter(|dir| !dir.as_os_str().is_empty()) else {
            return false;
        };
        let probe =
            |name: &str| dir.join(format!(".ignite-clone-probe-{}-{name}", std::process::id()));
        let (source, target) = (probe("source"), probe("target"));
        let cloned = (|| -> io::Result<bool> {
            let from = File::create_new(&source)?;
            io::Write::write_all(&mut &from, &[0; 4096])?;
            from.sync_all()?;
            let to = File::create_new(&target)?;
            Ok(clone_file(&from, &to).is_ok())
        })();
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&target);
        cloned.unwrap_or(false)
    }

    /// Walks `from` and clones each file with `FICLONE`, or copies it where the file system
    /// cannot; directories and links are made again with the source's mode and times.
    fn clone_tree(&self, from: &Path, to: &Path) -> io::Result<()> {
        clone_entry(from, to)
    }
}

/// Makes `to` share the blocks of `from`.
fn clone_file(from: &File, to: &File) -> io::Result<()> {
    // SAFETY: both descriptors are open for the call; `FICLONE` takes the source descriptor as
    // its argument and reads nothing else.
    if unsafe { libc::ioctl(to.as_raw_fd(), FICLONE, from.as_raw_fd()) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn clone_entry(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    let kind = meta.file_type();
    if kind.is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if kind.is_dir() {
        // Made writable first so its entries can be added, then given the source's mode.
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            clone_entry(&entry.path(), &to.join(entry.file_name()))?;
        }
        fs::set_permissions(to, fs::Permissions::from_mode(meta.mode() & 0o7777))?;
        return File::open(to)?.set_modified(meta.modified()?);
    }
    if !kind.is_file() {
        return Err(io::Error::other(format!(
            "{} is neither a file, a directory nor a link",
            from.display()
        )));
    }
    let source = File::open(from)?;
    // Created writable by its owner whatever the source's mode, which is set afterwards.
    let target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    if clone_file(&source, &target).is_err() {
        io::copy(&mut &source, &mut &target)?;
    }
    target.set_permissions(fs::Permissions::from_mode(meta.mode() & 0o7777))?;
    target.set_modified(meta.modified()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asking leaves nothing behind in the directory, whether or not its file system shares
    /// blocks, and a path with no existing directory is not a clone target.
    #[test]
    fn the_probe_leaves_no_files_and_a_missing_directory_is_no() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-clone-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let _ = Native.copies_are_clones(&dir.join("file"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        assert!(!Native.copies_are_clones(&dir.join("missing/file")));
        fs::remove_dir_all(&dir).unwrap();
    }
}
