//! Shared helpers for `beryl_desktop` integration and host tests: paths to the compiled C stub
//! libraries and a helper that installs a library into an update version folder with an unsigned
//! manifest.
#![allow(
    dead_code,
    reason = "Cargo compiles tests/*.rs as a standalone test target where these helpers have no caller"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use beryl_update::Layout;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The library's file name inside a version folder.
#[cfg(target_os = "macos")]
const LIBRARY: &str = "libberyl_game.dylib";
#[cfg(not(target_os = "macos"))]
const LIBRARY: &str = "beryl_game.dll";

/// A temporary folder under `std::env::temp_dir()`, removed when dropped.
pub struct Scratch(PathBuf);

impl Scratch {
    /// Creates a fresh empty folder whose name includes `name`, the process ID and a counter.
    pub fn new(name: &str) -> Scratch {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("beryl-desktop-{name}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch directory");
        Scratch(path)
    }

    /// The folder's path.
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The stub library that exports the full C interface and does nothing.
pub fn stub_ok() -> &'static Path {
    Path::new(env!("BERYL_STUB_OK"))
}

/// The stub library that reports a different `beryl_interface_version` major.
pub fn stub_bad_major() -> &'static Path {
    Path::new(env!("BERYL_STUB_BAD_MAJOR"))
}

/// The stub library whose `beryl_client_new` returns `NULL`.
pub fn stub_null_start() -> &'static Path {
    Path::new(env!("BERYL_STUB_NULL_START"))
}

/// The stub library that aborts inside `beryl_client_frame`.
pub fn stub_abort_frame() -> &'static Path {
    Path::new(env!("BERYL_STUB_ABORT_FRAME"))
}

/// Copies `library` into `update/versions/<sha>/` under `data_dir` with an unsigned
/// `manifest.json` (for tests that bypass the updater), and returns the version folder.
pub fn install_version(
    data_dir: &Path,
    sha: &str,
    serial: u64,
    interface_major: u32,
    library: &Path,
) -> PathBuf {
    let layout = Layout::new(data_dir);
    let dir = layout.version(sha);
    std::fs::create_dir_all(&dir).expect("create version directory");
    std::fs::copy(library, dir.join(LIBRARY)).expect("copy library into version directory");
    let platform = if cfg!(target_os = "macos") {
        "macos-arm64"
    } else {
        "windows-x64"
    };
    let manifest = format!(
        "{{\n  \"format\": 1,\n  \"serial\": {serial},\n  \"sha\": \"{sha}\",\n  \
         \"built_at\": \"2026-12-01T00:00:00Z\",\n  \"platform\": \"{platform}\",\n  \
         \"interface\": [{interface_major}, 1],\n  \"save_format\": 1,\n  \
         \"files\": []\n}}\n"
    );
    std::fs::write(layout.manifest(sha), manifest).expect("write unsigned manifest");
    dir
}
