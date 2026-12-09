//! Holds the same per-profile data-folder lock as the developer app. The host owns the file
//! so the lock stays held when the library is reloaded or replaced.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

pub const ALREADY_RUNNING: &str = "Vellum is already running.";

pub fn lock(base: &Path) -> Result<Option<File>, String> {
    let dir = data_dir(base, std::env::var("VELLUM_PROFILE").ok().as_deref());
    match try_lock(&dir) {
        Ok(file) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Err(ALREADY_RUNNING.to_owned()),
        Err(TryLockError::Error(error)) => {
            eprintln!(
                "vellum: the data folder {} could not be locked: {error}",
                dir.display()
            );
            Ok(None)
        }
    }
}

/// Whether this process uses the default profile, whose data folder is the base folder itself
/// rather than a named profile under `profiles/`.
pub fn is_default_profile() -> bool {
    let base = Path::new("");
    data_dir(base, std::env::var("VELLUM_PROFILE").ok().as_deref()) == base
}

fn try_lock(dir: &Path) -> Result<File, TryLockError> {
    std::fs::create_dir_all(dir).map_err(TryLockError::Error)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(".lock"))
        .map_err(TryLockError::Error)?;
    file.try_lock()?;
    Ok(file)
}

/// The library puts a named profile under `profiles`. Use the same portable names
/// as `vellum_shell` so both desktop hosts lock the folder that saves the game.
fn data_dir(base: &Path, profile: Option<&str>) -> PathBuf {
    let name = profile
        .filter(|name| {
            !name.is_empty()
                && name.len() <= 255
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        .map(str::to_ascii_lowercase);
    if let Some(name) = name {
        let reserved = matches!(name.as_str(), "con" | "prn" | "aux" | "nul")
            || matches!(
                name.as_bytes(),
                [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
            );
        if !reserved {
            return base.join("profiles").join(name);
        }
    }
    base.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_host_cannot_claim_the_same_profile() {
        let scratch = crate::support::Scratch::new("instance");
        let base = scratch.path();
        let first = data_dir(base, Some("Seat-1"));
        assert_eq!(first, base.join("profiles").join("seat-1"));
        assert_eq!(data_dir(base, Some("NUL")), base);
        let held = try_lock(&first).unwrap();
        assert!(matches!(try_lock(&first), Err(TryLockError::WouldBlock)));
        assert!(try_lock(&data_dir(base, Some("seat-2"))).is_ok());
        drop(held);
        assert!(try_lock(&first).is_ok());
    }
}
