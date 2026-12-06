//! Confined filesystem operations under the update folder.
//!
//! The OS-provided data root (`data`, the parent of `update/`) may itself live behind a symlink
//! according to the platform's per-user directory policy (for example `/var -> /private/var` on
//! macOS, or a relocated profile directory). Every update-controlled component starting at
//! `update/` is traversed without following symlinks or Windows reparse points.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic counter for staging temporary filenames so concurrent or repeated calls within one
/// process never collide and never open a pre-existing path.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Whether `meta` (from [`fs::symlink_metadata`] or an opened handle) is a symlink or Windows
/// reparse point.
pub(crate) fn is_link_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// An error returned when an update-controlled path component is a symlink or reparse point.
pub(crate) fn link_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{} traverses a symbolic link or reparse point",
            path.display()
        ),
    )
}

fn not_dir_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} is not a directory", path.display()),
    )
}

fn not_file_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} is not a regular file", path.display()),
    )
}

fn bad_relative_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} is not a relative path", path.display()),
    )
}

/// Configures `opts` so opening the final component refuses to follow symlinks on Unix, or opens
/// a reparse point directly on Windows so [`check_opened_regular`] can reject it.
#[cfg(unix)]
pub(crate) fn apply_no_follow(opts: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    const O_NOFOLLOW: i32 = 0x0100;
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        any(target_arch = "aarch64", target_arch = "arm")
    ))]
    const O_NOFOLLOW: i32 = 0o0_100_000;
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        not(any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    const O_NOFOLLOW: i32 = 0o0_400_000;
    opts.custom_flags(O_NOFOLLOW);
}

/// Configures `opts` so Windows opens a reparse point itself rather than following it, allowing
/// [`check_opened_regular`] to reject it immediately.
#[cfg(windows)]
pub(crate) fn apply_no_follow(opts: &mut OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn apply_no_follow(_opts: &mut OpenOptions) {}

/// Verifies that an already-opened handle refers to a regular file and not a symlink or reparse
/// point.
pub(crate) fn check_opened_regular(file: &File, path: &Path) -> io::Result<()> {
    let meta = file.metadata()?;
    if is_link_or_reparse(&meta) {
        return Err(link_error(path));
    }
    if !meta.file_type().is_file() {
        return Err(not_file_error(path));
    }
    Ok(())
}

/// Rejects `path` if it exists and is a symlink or reparse point, or is not a directory.
pub(crate) fn reject_link_dir(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if is_link_or_reparse(&meta) {
                Err(link_error(path))
            } else if !meta.file_type().is_dir() {
                Err(not_dir_error(path))
            } else {
                Ok(())
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Rejects `path` if it exists and is a symlink or reparse point, or is not a regular file.
pub(crate) fn reject_link_file(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if is_link_or_reparse(&meta) {
                Err(link_error(path))
            } else if !meta.file_type().is_file() {
                Err(not_file_error(path))
            } else {
                Ok(())
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Splits `root` (`<data>/update`) into the OS-provided data root `<data>` and the first
/// update-controlled component (`update`).
fn root_anchor(root: &Path) -> io::Result<(PathBuf, std::ffi::OsString)> {
    let Some(name) = root.file_name() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("update root {} has no directory name", root.display()),
        ));
    };
    let anchor = match root.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Ok((anchor, name.to_os_string()))
}

/// Extracts normal path components from `rel`, rejecting empty paths, `.`, `..`, root or drive
/// prefixes.
fn normal_components(rel: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_os_string()),
            _ => return Err(bad_relative_error(rel)),
        }
    }
    Ok(parts)
}

/// Walks update-controlled directory components starting from `<data>/update` through `dirs`.
/// When `create` is true, ensures `<data>` exists (following OS per-user directory policy) and
/// creates each missing update-controlled directory without following links.
pub(crate) fn walk_dirs(
    root: &Path,
    dirs: &[std::ffi::OsString],
    create: bool,
) -> io::Result<PathBuf> {
    let (anchor, update_name) = root_anchor(root)?;
    if create && !anchor.exists() {
        fs::create_dir_all(&anchor)?;
    }
    let mut cur = anchor;
    for part in std::iter::once(&update_name).chain(dirs.iter()) {
        cur.push(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if is_link_or_reparse(&meta) {
                    return Err(link_error(&cur));
                }
                if !meta.file_type().is_dir() {
                    return Err(not_dir_error(&cur));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Err(error);
                }
                match fs::create_dir(&cur) {
                    Ok(()) => {}
                    Err(create_err) if create_err.kind() == io::ErrorKind::AlreadyExists => {
                        let meta = fs::symlink_metadata(&cur)?;
                        if is_link_or_reparse(&meta) {
                            return Err(link_error(&cur));
                        }
                        if !meta.file_type().is_dir() {
                            return Err(not_dir_error(&cur));
                        }
                    }
                    Err(create_err) => return Err(create_err),
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(cur)
}

/// Splits `rel` into `(parent_dirs, leaf_name)`, rejecting non-normal or empty paths.
fn split_leaf(rel: &Path) -> io::Result<(Vec<std::ffi::OsString>, std::ffi::OsString)> {
    let mut parts = normal_components(rel)?;
    let Some(leaf) = parts.pop() else {
        return Err(bad_relative_error(rel));
    };
    Ok((parts, leaf))
}

/// Ensures the directory `rel` under `root` exists, rejecting any symlink or reparse point at
/// `update/` or any component of `rel`.
#[cfg(feature = "updater")]
pub(crate) fn ensure_dir(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    let parts = normal_components(rel)?;
    walk_dirs(root, &parts, true)
}

/// Opens an existing regular file at `rel` under `root` for reading without following symlinks
/// or reparse points at any update-controlled component.
pub(crate) fn open_read(root: &Path, rel: &Path) -> io::Result<File> {
    let (parents, leaf) = split_leaf(rel)?;
    let dir = walk_dirs(root, &parents, false)?;
    let target = dir.join(leaf);
    let meta = fs::symlink_metadata(&target)?;
    if is_link_or_reparse(&meta) {
        return Err(link_error(&target));
    }
    if !meta.file_type().is_file() {
        return Err(not_file_error(&target));
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    apply_no_follow(&mut opts);
    let file = opts.open(&target)?;
    check_opened_regular(&file, &target)?;
    Ok(file)
}

/// Reads an existing regular file at `rel` under `root` without following symlinks or reparse
/// points.
#[cfg(feature = "updater")]
pub(crate) fn read_bytes(root: &Path, rel: &Path) -> io::Result<Vec<u8>> {
    let mut file = open_read(root, rel)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Reads an existing regular file at `rel` under `root` without following symlinks or reparse
/// points, refusing files larger than `max_bytes`.
pub(crate) fn read_bytes_capped(root: &Path, rel: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    let mut file = open_read(root, rel)?;
    let len = file.metadata()?.len();
    if len > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} is {len} bytes, over the {max_bytes}-byte limit",
                rel.display()
            ),
        ));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Resolves an existing regular file at `rel` under `root` without following symlinks or reparse
/// points at `root`'s leaf or any component of `rel`, and verifies the canonicalized file path
/// stays inside the canonicalized `root`.
pub(crate) fn resolve_file(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    let (parents, leaf) = split_leaf(rel)?;
    let root_dir = walk_dirs(root, &[], false)?;
    let dir = walk_dirs(root, &parents, false)?;
    let target = dir.join(leaf);
    let meta = fs::symlink_metadata(&target)?;
    if is_link_or_reparse(&meta) {
        return Err(link_error(&target));
    }
    if !meta.file_type().is_file() {
        return Err(not_file_error(&target));
    }
    let resolved_root = fs::canonicalize(&root_dir)?;
    let resolved_target = fs::canonicalize(&target)?;
    if !resolved_target.starts_with(&resolved_root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} resolves outside {}",
                target.display(),
                root_dir.display()
            ),
        ));
    }
    Ok(resolved_target)
}

/// Resolves an existing directory at `rel` under `root` (or `root` itself when `rel` is empty)
/// without following symlinks or reparse points at `root`'s leaf or any component of `rel`, and
/// verifies the canonicalized directory stays inside the canonicalized `root`.
pub(crate) fn resolve_dir(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    let parts = normal_components(rel)?;
    let root_dir = walk_dirs(root, &[], false)?;
    let target_dir = walk_dirs(root, &parts, false)?;
    let resolved_root = fs::canonicalize(&root_dir)?;
    let resolved_target = fs::canonicalize(&target_dir)?;
    if !resolved_target.starts_with(&resolved_root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} resolves outside {}",
                target_dir.display(),
                root_dir.display()
            ),
        ));
    }
    Ok(resolved_target)
}

/// Returns the metadata of `rel` under `root` without following symlinks or reparse points at
/// any update-controlled component.
pub(crate) fn metadata(root: &Path, rel: &Path) -> io::Result<fs::Metadata> {
    let (parents, leaf) = split_leaf(rel)?;
    let dir = walk_dirs(root, &parents, false)?;
    let target = dir.join(leaf);
    let meta = fs::symlink_metadata(&target)?;
    if is_link_or_reparse(&meta) {
        return Err(link_error(&target));
    }
    Ok(meta)
}

/// Opens `rel` under `root` for writing (either appending or truncating/creating) without
/// following symlinks or reparse points at any update-controlled component.
#[cfg(feature = "updater")]
pub(crate) fn open_write(root: &Path, rel: &Path, append: bool) -> io::Result<File> {
    let (parents, leaf) = split_leaf(rel)?;
    let dir = walk_dirs(root, &parents, true)?;
    let target = dir.join(leaf);
    reject_link_file(&target)?;
    let mut opts = OpenOptions::new();
    if append {
        opts.write(true).append(true);
    } else {
        opts.write(true).create(true).truncate(true);
    }
    apply_no_follow(&mut opts);
    let file = opts.open(&target)?;
    check_opened_regular(&file, &target)?;
    Ok(file)
}

/// Locks the file shared by writers of current.json without following links.
pub(crate) fn lock_current(root: &Path) -> io::Result<File> {
    let dir = walk_dirs(root, &[], true)?;
    let target = dir.join("current.lock");
    reject_link_file(&target)?;
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(false);
    apply_no_follow(&mut opts);
    let file = opts.open(&target)?;
    check_opened_regular(&file, &target)?;
    file.lock()?;
    Ok(file)
}

/// Creates a brand-new temporary file in `dir` (which must already be verified) with a unique
/// name using `create_new(true)`, never following a pre-existing symlink.
pub(crate) fn create_temp_file(dir: &Path, prefix: &str) -> io::Result<(PathBuf, File)> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!("{prefix}.{pid}.{seq}.partial"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        apply_no_follow(&mut opts);
        match opts.open(&candidate) {
            Ok(file) => {
                check_opened_regular(&file, &candidate)?;
                return Ok((candidate, file));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("could not create temporary file in {}", dir.display()),
    ))
}

/// Writes `bytes` atomically to `rel` under `root`, rejecting symlinks and reparse points at
/// every update-controlled component.
pub(crate) fn write_atomic(root: &Path, rel: &Path, bytes: &[u8]) -> io::Result<()> {
    let (parents, leaf) = split_leaf(rel)?;
    let dir = walk_dirs(root, &parents, true)?;
    let target = dir.join(&leaf);
    reject_link_file(&target)?;
    let name = leaf.to_string_lossy();
    let (partial, mut file) = create_temp_file(&dir, &name)?;
    let write_res = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = write_res {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    if let Err(error) = reject_link_file(&target).and_then(|()| fs::rename(&partial, &target)) {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    sync_dir(&dir);
    Ok(())
}

/// Renames a regular file from `from_rel` to `to_rel` under `root`, rejecting symlinks and
/// reparse points at every update-controlled component.
#[cfg(feature = "updater")]
pub(crate) fn rename_file(root: &Path, from_rel: &Path, to_rel: &Path) -> io::Result<()> {
    let (from_parents, from_leaf) = split_leaf(from_rel)?;
    let from_dir = walk_dirs(root, &from_parents, false)?;
    let from = from_dir.join(from_leaf);
    let from_meta = fs::symlink_metadata(&from)?;
    if is_link_or_reparse(&from_meta) {
        return Err(link_error(&from));
    }
    if !from_meta.file_type().is_file() {
        return Err(not_file_error(&from));
    }

    let (to_parents, to_leaf) = split_leaf(to_rel)?;
    let to_dir = walk_dirs(root, &to_parents, true)?;
    let to = to_dir.join(to_leaf);
    reject_link_file(&to)?;
    fs::rename(&from, &to)?;
    sync_dir(&to_dir);
    Ok(())
}

/// Hard-links or copies a regular file from `from_rel` to `to_rel` under `root`, rejecting
/// symlinks and reparse points at every update-controlled component.
pub(crate) fn link_or_copy(root: &Path, from_rel: &Path, to_rel: &Path) -> io::Result<()> {
    let (from_parents, from_leaf) = split_leaf(from_rel)?;
    let from_dir = walk_dirs(root, &from_parents, false)?;
    let from = from_dir.join(from_leaf);
    let from_meta = fs::symlink_metadata(&from)?;
    if is_link_or_reparse(&from_meta) {
        return Err(link_error(&from));
    }
    if !from_meta.file_type().is_file() {
        return Err(not_file_error(&from));
    }

    let (to_parents, to_leaf) = split_leaf(to_rel)?;
    let to_dir = walk_dirs(root, &to_parents, true)?;
    let to = to_dir.join(&to_leaf);
    reject_link_file(&to)?;

    let prefix = to_leaf.to_string_lossy();
    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let staged = to_dir.join(format!("{prefix}.{pid}.{seq}.stage"));
    if fs::hard_link(&from, &staged).is_err() {
        let mut src = open_read(root, from_rel)?;
        let (temp, mut dst) = create_temp_file(&to_dir, &prefix)?;
        let copy_res = (|| -> io::Result<()> {
            io::copy(&mut src, &mut dst)?;
            dst.sync_all()?;
            Ok(())
        })();
        drop(dst);
        if let Err(error) = copy_res {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        if let Err(error) = reject_link_file(&to).and_then(|()| fs::rename(&temp, &to)) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        sync_dir(&to_dir);
        return Ok(());
    }
    if let Err(error) = reject_link_file(&to).and_then(|()| fs::rename(&staged, &to)) {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    sync_dir(&to_dir);
    Ok(())
}

/// Removes the regular file at `rel` under `root` if it exists. Rejects symlinks and reparse
/// points at any update-controlled component.
pub(crate) fn remove_file(root: &Path, rel: &Path) -> io::Result<()> {
    let (parents, leaf) = split_leaf(rel)?;
    let dir = match walk_dirs(root, &parents, false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let target = dir.join(leaf);
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            if is_link_or_reparse(&meta) {
                return Err(link_error(&target));
            }
            if !meta.file_type().is_file() {
                return Err(not_file_error(&target));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    match fs::remove_file(&target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Recursively deletes the directory at `rel` under `root`, rejecting any symlink or reparse
/// point at any update-controlled component or inside the directory tree.
pub(crate) fn remove_dir_all(root: &Path, rel: &Path) -> io::Result<()> {
    let (parents, leaf) = split_leaf(rel)?;
    let parent_dir = match walk_dirs(root, &parents, false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let target = parent_dir.join(leaf);
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            if is_link_or_reparse(&meta) {
                return Err(link_error(&target));
            }
            if !meta.file_type().is_dir() {
                return Err(not_dir_error(&target));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    remove_dir_tree(&target)
}

fn remove_dir_tree(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if is_link_or_reparse(&meta) {
            return Err(link_error(&path));
        }
        if meta.file_type().is_dir() {
            remove_dir_tree(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
    }
    fs::remove_dir(dir)
}

/// Lists sorted `(name, path)` entries of directory `rel` under `root`, rejecting symlinks and
/// reparse points along the path to `rel`. Returns an empty list if `rel` does not exist.
pub(crate) fn read_dir_entries(root: &Path, rel: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let parts = normal_components(rel)?;
    let dir = match walk_dirs(root, &parts, false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        entries.push((
            entry.file_name().to_string_lossy().into_owned(),
            entry.path(),
        ));
    }
    entries.sort();
    Ok(entries)
}

/// Flushes a directory entry update on Unix.
pub(crate) fn sync_dir(dir: &Path) {
    if cfg!(unix)
        && let Ok(dir) = File::open(dir)
    {
        let _ = dir.sync_all();
    }
}
