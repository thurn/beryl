//! File access times and diagnostics shared by the scan and compressed face caches.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

type ErrorHandler = fn(&str, &Path, &io::Error);
static ERROR_HANDLER: OnceLock<ErrorHandler> = OnceLock::new();

/// Sends cache errors to the app's journal when the host has one.
pub fn set_cache_error_handler(handler: ErrorHandler) {
    let _ = ERROR_HANDLER.set(handler);
}

/// Reports a cache operation failure. A missing file is an ordinary cache miss.
pub fn report_cache_error(operation: &str, path: &Path, error: &io::Error) {
    if error.kind() == io::ErrorKind::NotFound {
        return;
    }
    if let Some(handler) = ERROR_HANDLER.get() {
        handler(operation, path, error);
    } else {
        eprintln!(
            "vellum_art: could not {operation} {}: {error}",
            path.display()
        );
    }
}

/// Checks for a cached file and updates its modification time if it is at least a day old.
/// Returns whether the file was found. A timestamp update failure still allows a read.
pub fn touch(path: &Path) -> bool {
    let metadata = match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return false,
        Err(error) => {
            report_cache_error("inspect cache file", path, &error);
            return false;
        }
    };
    let now = SystemTime::now();
    let update = metadata.modified().and_then(|modified| {
        if now.duration_since(modified).unwrap_or_default() >= Duration::from_hours(24) {
            OpenOptions::new()
                .write(true)
                .open(path)?
                .set_modified(now)?;
        }
        Ok(())
    });
    match update {
        Ok(()) => true,
        Err(error) => {
            report_cache_error("refresh cache file", path, &error);
            error.kind() != io::ErrorKind::NotFound
        }
    }
}
