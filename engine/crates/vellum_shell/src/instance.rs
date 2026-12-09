//! One running app per data folder. Two apps on one folder would both resume the newest replay
//! and rewrite the same file, which can corrupt the game.

use std::fs::{File, TryLockError};
use std::path::Path;

/// The name of the lock file inside a data folder.
const LOCK_FILE: &str = ".lock";

/// An exclusive lock on a data folder, held while this value lives. The operating system
/// releases it when the process ends, so a crash never leaves the folder locked.
#[derive(Debug)]
pub struct InstanceLock {
    /// `None` when the folder cannot be written: no game can be saved there either, so there is
    /// nothing to protect and the app still starts.
    _file: Option<File>,
}

/// Another instance holds the data folder's lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken;

impl InstanceLock {
    /// Locks `<dir>/.lock`, creating the folder and the file if needed.
    ///
    /// # Errors
    /// [`Taken`] when another instance holds the lock. A folder or file that cannot be created
    /// or locked is journaled and gives a lock that holds nothing.
    pub fn acquire(dir: &Path) -> Result<InstanceLock, Taken> {
        let opened = std::fs::create_dir_all(dir).and_then(|()| {
            File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join(LOCK_FILE))
        });
        let file = match opened {
            Ok(file) => file,
            Err(error) => return Ok(Self::unlocked(dir, &error)),
        };
        match file.try_lock() {
            Ok(()) => Ok(InstanceLock { _file: Some(file) }),
            Err(TryLockError::WouldBlock) => Err(Taken),
            Err(TryLockError::Error(error)) => Ok(Self::unlocked(dir, &error)),
        }
    }

    fn unlocked(dir: &Path, error: &std::io::Error) -> InstanceLock {
        vellum_session::journal::warn(
            "app",
            "the data folder could not be locked",
            serde_json::json!({ "dir": dir.display().to_string(), "error": error.to_string() }),
        );
        InstanceLock { _file: None }
    }
}
