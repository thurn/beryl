//! The file operations that put a new host in place, one for each kind of host. Each one builds
//! the new host completely beside the running one first, so that a failure part way leaves the
//! running host as it was and at most a `.new` leftover, which the next start deletes.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{Kind, Planned, RunningHost};
use crate::confined;
use crate::manifest::File;

/// The mode of an executable: 755.
const EXECUTABLE: u32 = 0o755;

/// The mode of any other file: 644.
const READABLE: u32 = 0o644;

/// Linux: writes `<exe>.new` beside the host, flushes it, sets mode 755 and renames it over the
/// executable, which a running process may have.
pub(super) fn linux(host: &RunningHost, source: &Path, file: &File) -> io::Result<()> {
    let new = host.sibling(".new");
    copy_verified(source, &new, file, EXECUTABLE)?;
    rename_or_remove(&new, &host.path)
}

/// Windows: writes `<exe>.new`, renames the running executable to `<exe>.old` (Windows allows
/// renaming a running executable but not replacing it) and renames `<exe>.new` into its place.
/// The next start deletes `<exe>.old`.
pub(super) fn windows(host: &RunningHost, source: &Path, file: &File) -> io::Result<()> {
    let new = host.sibling(".new");
    copy_verified(source, &new, file, EXECUTABLE)?;
    let old = host.sibling(".old");
    let moved = remove(Kind::WindowsExe, &old).and_then(|()| fs::rename(&host.path, &old));
    if let Err(error) = moved {
        let _ = fs::remove_file(&new);
        return Err(error);
    }
    if let Err(error) = fs::rename(&new, &host.path) {
        let _ = fs::rename(&old, &host.path);
        let _ = fs::remove_file(&new);
        return Err(error);
    }
    confined::sync_dir(host.parent());
    Ok(())
}

/// macOS: assembles `<name>.app.new` beside the running bundle (on the same volume, so the
/// renames are atomic), checks it with `codesign`, then renames the running bundle to
/// `<name>.app.old` and the new one into its place. The next start deletes `<name>.app.old`.
///
/// Files under `Contents/MacOS/` get mode 755 and the rest 644: the manifest carries no modes,
/// and only the bundle's executables need one.
pub(super) fn bundle(
    host: &RunningHost,
    sources: &[(&Planned<'_>, PathBuf)],
    codesign: &dyn Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let new = host.sibling(".new");
    remove(Kind::MacBundle, &new)?;
    let assembled = (|| -> io::Result<()> {
        fs::create_dir(&new)?;
        for (planned, source) in sources {
            let to = new.join(&planned.rest);
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir)?;
                confined::reject_link_dir(dir)?;
            }
            let mode = if planned.rest.starts_with("Contents/MacOS") {
                EXECUTABLE
            } else {
                READABLE
            };
            copy_verified(source, &to, planned.file, mode)?;
        }
        codesign(&new)
    })();
    if let Err(error) = assembled {
        let _ = remove(Kind::MacBundle, &new);
        return Err(error);
    }
    let old = host.sibling(".old");
    let moved = remove(Kind::MacBundle, &old).and_then(|()| fs::rename(&host.path, &old));
    if let Err(error) = moved {
        let _ = remove(Kind::MacBundle, &new);
        return Err(error);
    }
    if let Err(error) = fs::rename(&new, &host.path) {
        let _ = fs::rename(&old, &host.path);
        let _ = remove(Kind::MacBundle, &new);
        return Err(error);
    }
    confined::sync_dir(host.parent());
    Ok(())
}

/// Deletes a leftover host at `path`: a bundle folder on macOS, a file elsewhere. A missing one
/// is fine; a symbolic link is refused rather than followed.
pub(super) fn remove(kind: Kind, path: &Path) -> io::Result<()> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(());
    };
    match kind {
        Kind::MacBundle => confined::remove_dir_all(dir, Path::new(name)),
        Kind::WindowsExe | Kind::LinuxExe => confined::remove_file(dir, Path::new(name)),
    }
}

/// Renames `from` over `to`, deleting `from` when that fails.
fn rename_or_remove(from: &Path, to: &Path) -> io::Result<()> {
    if let Err(error) = fs::rename(from, to) {
        let _ = fs::remove_file(from);
        return Err(error);
    }
    confined::sync_dir(to.parent().unwrap_or(Path::new(".")));
    Ok(())
}

/// Copies the stored file `source` to a new file `to`, flushed and with `mode` on Unix, checking
/// as it copies that the bytes have the size and SHA-256 the signed manifest lists for `file`.
/// A file already at `to` is replaced; a mismatch deletes the copy.
fn copy_verified(source: &Path, to: &Path, file: &File, mode: u32) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    confined::apply_no_follow(&mut opts);
    let mut from = opts.open(source)?;
    confined::check_opened_regular(&from, source)?;
    confined::reject_link_file(to)?;
    match fs::remove_file(to) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    confined::apply_no_follow(&mut opts);
    let mut out = opts.open(to)?;
    let copied = (|| -> io::Result<()> {
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut buffer = vec![0; 256 << 10];
        loop {
            let read = from.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            out.write_all(&buffer[..read])?;
            size += read as u64;
        }
        if size != file.size || crate::verify::hex(&hasher.finalize()) != file.sha256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} does not match its signed size and SHA-256", file.path),
            ));
        }
        set_mode(&out, mode)?;
        out.sync_all()
    })();
    drop(out);
    if copied.is_err() {
        let _ = fs::remove_file(to);
    }
    copied
}

#[cfg(unix)]
fn set_mode(file: &fs::File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_file: &fs::File, _mode: u32) -> io::Result<()> {
    Ok(())
}
