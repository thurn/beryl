//! Bounds the disk caches for card scans and compressed faces.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use vellum_art::report_cache_error;
pub use vellum_art::{set_cache_error_handler, touch};

/// The byte limit for each cache, 2 GiB.
pub const CAP_BYTES: u64 = 2 << 30;
/// The fraction to stay below after trimming, leaving space for new images.
pub const KEEP_RATIO: f64 = 0.9;

/// The sizes seen and files removed in one trim. Concurrent cache writes may change the
/// directory's size after it is counted.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TrimReport {
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub files_removed: usize,
}

struct Entry {
    path: PathBuf,
    bytes: u64,
    used: SystemTime,
}

/// Counts regular cache files recursively and, above `cap_bytes`, removes them in order of
/// oldest use until the size is below `cap_bytes * keep_ratio` (a fraction from zero to one).
/// Symlinks, in-progress writes and the scan cache's missing-image ledger are skipped.
#[must_use]
pub fn trim(dir: &Path, cap_bytes: u64, keep_ratio: f64) -> TrimReport {
    let mut files = Vec::new();
    if cache_metadata(fs::symlink_metadata(dir), dir).is_some_and(|metadata| metadata.is_dir()) {
        collect(dir, &mut files);
    }
    let mut bytes: u64 = files.iter().map(|file| file.bytes).sum();
    let mut report = TrimReport {
        bytes_before: bytes,
        bytes_after: bytes,
        files_removed: 0,
    };
    if bytes <= cap_bytes {
        return report;
    }
    let target = (cap_bytes as f64 * keep_ratio.clamp(0.0, 1.0)).ceil() as u64;
    files.sort_unstable_by(|a, b| (a.used, &a.path).cmp(&(b.used, &b.path)));
    for file in files {
        if bytes == 0 || bytes < target {
            break;
        }
        // A face worker may have used or replaced this file since the walk.
        match fs::symlink_metadata(&file.path)
            .and_then(|metadata| Ok((metadata.is_file(), metadata.len(), metadata.modified()?)))
        {
            Ok((true, size, used)) if size == file.bytes && used == file.used => {}
            Ok((true, size, _)) => {
                bytes = bytes - file.bytes + size;
                continue;
            }
            Ok((false, _, _)) => {
                bytes -= file.bytes;
                continue;
            }
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound {
                    bytes -= file.bytes;
                }
                report_cache_error("inspect cache file", &file.path, &error);
                continue;
            }
        }
        match fs::remove_file(&file.path) {
            Ok(()) => {
                bytes -= file.bytes;
                report.files_removed += 1;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => bytes -= file.bytes,
            Err(error) => report_cache_error("remove cache file", &file.path, &error),
        }
    }
    report.bytes_after = bytes;
    report
}

fn collect(dir: &Path, files: &mut Vec<Entry>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            report_cache_error("read cache directory", dir, &error);
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                report_cache_error("read cache directory entry", dir, &error);
                continue;
            }
        };
        let path = entry.path();
        let Some(metadata) = cache_metadata(entry.metadata(), &path) else {
            continue;
        };
        if metadata.is_dir() {
            collect(&path, files);
        } else if metadata.is_file() && cache_entry(&path) {
            match metadata.modified() {
                Ok(used) => files.push(Entry {
                    path,
                    bytes: metadata.len(),
                    used,
                }),
                Err(error) => report_cache_error("read cache file time", &path, &error),
            }
        }
    }
}

fn cache_metadata(metadata: io::Result<Metadata>, path: &Path) -> Option<Metadata> {
    metadata
        .inspect_err(|error| report_cache_error("inspect cache file", path, error))
        .ok()
}

fn cache_entry(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    let extension = path.extension().and_then(|ext| ext.to_str());
    !matches!(name, Some("missing.json" | "missing.json.unreadable"))
        && !extension.is_some_and(|ext| ext == "part" || ext.starts_with("part-"))
}
