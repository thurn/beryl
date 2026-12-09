//! Writing a file so that a crash leaves either the old file or the new one, never half of one.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::confined;

/// Writes `bytes` to `path`: whole into a fresh temporary file beside it, flushed to the disk
/// with `fsync`, and then renamed over `path`. Refuses to traverse a symbolic link or reparse
/// point at the parent folder or target path, and creates the temporary file exclusively so a
/// pre-existing link is never followed.
///
/// # Errors
///
/// When the folder cannot be made, the folder or target is a symbolic link or reparse point, or
/// the file cannot be written or renamed. The old file is then untouched.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = stage(path, bytes)?;
    if let Err(error) = confined::reject_link_file(path).and_then(|()| fs::rename(&partial, path)) {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    if let Some(dir) = path.parent() {
        confined::sync_dir(dir);
    }
    Ok(())
}

/// The first half of [`write_atomic`]: the temporary file, written and flushed, but not renamed.
pub(crate) fn stage(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let dir = path.parent().unwrap_or(Path::new("."));
    confined::reject_link_dir(dir)?;
    fs::create_dir_all(dir)?;
    confined::reject_link_dir(dir)?;
    confined::reject_link_file(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (partial, mut file) = confined::create_temp_file(dir, &name)?;
    let result = (|| -> io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = result {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    Ok(partial)
}
