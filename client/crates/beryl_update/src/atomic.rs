//! Writing a file so that a crash leaves either the old file or the new one, never half of one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Writes `bytes` to `path`: whole into a temporary file beside it, flushed to the disk with
/// `fsync`, and then renamed over `path`. The temporary file's name holds the process id, so the
/// host and the library never write the same one.
///
/// # Errors
///
/// When the folder cannot be made or the file cannot be written or renamed. The old file is then
/// untouched.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = stage(path, bytes)?;
    if let Err(error) = fs::rename(&partial, path) {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    sync_parent(path);
    Ok(())
}

/// The first half of [`write_atomic`]: the temporary file, written and flushed, but not renamed.
pub(crate) fn stage(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let partial = dir.join(format!("{name}.{}.partial", std::process::id()));
    let mut file = File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(partial)
}

/// Flushes the rename itself to the disk on Unix, where a folder can be opened and synced.
/// Windows has no such call for a folder, and its rename is already written through.
fn sync_parent(path: &Path) {
    if cfg!(unix)
        && let Some(dir) = path.parent()
        && let Ok(dir) = File::open(dir)
    {
        let _ = dir.sync_all();
    }
}
