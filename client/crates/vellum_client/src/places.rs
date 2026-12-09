//! Where the app's files go, and the times and checkout its frame log names.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The time, in milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The checkout the app was built from: three directories above this crate's.
pub(crate) fn checkout() -> String {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.ancestors().nth(3).unwrap_or(manifest);
    root.canonicalize()
        .unwrap_or_else(|_| root.to_owned())
        .display()
        .to_string()
}

/// Where frame logs go: `$VELLUM_CACHE/b3d/frames` when `VELLUM_CACHE` is set, so that developers
/// find them with the other output of their runs, and otherwise `frames` in the app's own cache
/// folder (`com.playvellum`, beside the scan cache), where the app's sweep at start removes
/// the ones older than two weeks.
pub(crate) fn frames_dir() -> PathBuf {
    if std::env::var_os("VELLUM_CACHE").is_some_and(|dir| !dir.is_empty()) {
        return cache_dir().join("b3d").join("frames");
    }
    let art = vellum_host::Scans::app().art;
    art.parent()
        .map_or_else(PathBuf::new, Path::to_owned)
        .join("frames")
}

/// `$VELLUM_CACHE/b3d/out`, where the pictures of `just client live png` go, as those of
/// `just client png` do.
#[cfg(all(feature = "tools", any(unix, windows)))]
pub(crate) fn out_dir() -> PathBuf {
    cache_dir().join("b3d").join("out")
}

/// The cache folder: `$VELLUM_CACHE` when set, else `~/Library/Caches/vellum` on macOS,
/// `%LOCALAPPDATA%\vellum` on Windows and `$XDG_CACHE_HOME/vellum` (or `~/.cache/vellum`) on
/// Linux, the same rule as `default_cache` in `tools/src/vellum_tools/paths.py`.
fn cache_dir() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|dir| !dir.is_empty());
    if let Some(dir) = var("VELLUM_CACHE") {
        return PathBuf::from(dir);
    }
    let base = if cfg!(windows) {
        PathBuf::from(var("LOCALAPPDATA").unwrap_or_default())
    } else if cfg!(target_os = "macos") {
        home().join("Library").join("Caches")
    } else {
        var("XDG_CACHE_HOME").map_or_else(|| home().join(".cache"), PathBuf::from)
    };
    base.join("vellum")
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}
