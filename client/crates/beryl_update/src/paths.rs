//! Where the update folder and the files in it are.

use std::path::{Path, PathBuf};

/// The update folder, `update/` under a data folder, and the paths of the files in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    root: PathBuf,
}

impl Layout {
    /// The update folder under the data folder `data`.
    pub fn new(data: &Path) -> Layout {
        Layout {
            root: data.join("update"),
        }
    }

    /// `update/` itself.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `update/current.json`, which says which version runs.
    pub fn current_file(&self) -> PathBuf {
        self.root.join("current.json")
    }

    /// `update/launches.json`, the host's log of its recent launches ([`crate::Launches`]).
    pub fn launches_file(&self) -> PathBuf {
        self.root.join("launches.json")
    }

    /// `update/versions/`, which holds one folder per version.
    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }

    /// `update/versions/<sha>/`, the folder of the version `sha`.
    pub fn version(&self, sha: &str) -> PathBuf {
        self.versions().join(sha)
    }

    /// `update/versions/<sha>/manifest.json`. It is written last, so a version folder that has
    /// one is complete.
    pub fn manifest(&self, sha: &str) -> PathBuf {
        self.version(sha).join(MANIFEST)
    }

    /// Whether the folder of version `sha` is complete: its manifest has been written.
    pub fn is_complete(&self, sha: &str) -> bool {
        is_name(sha) && self.manifest(sha).is_file()
    }

    /// `update/store/`, which holds downloaded files by content hash.
    pub fn store(&self) -> PathBuf {
        self.root.join("store")
    }

    /// `update/store/<sha256>`, the downloaded file whose SHA-256 is `sha256`.
    pub fn stored(&self, sha256: &str) -> PathBuf {
        self.store().join(sha256)
    }

    /// `update/staging/`, which holds downloads in progress.
    pub fn staging(&self) -> PathBuf {
        self.root.join("staging")
    }

    /// `update/staging/<sha256>.part`, the download in progress of the file `sha256`.
    pub fn partial(&self, sha256: &str) -> PathBuf {
        self.staging().join(format!("{sha256}.part"))
    }
}

/// The name of a version's manifest in its folder.
pub const MANIFEST: &str = "manifest.json";

/// Whether `name` can name a version or a stored file: 1 to 128 ASCII letters and digits. A
/// name read from `current.json` or a manifest is checked with this before it becomes a path, so
/// that no name reaches outside the update folder.
pub fn is_name(name: &str) -> bool {
    (1..=128).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The installed app's data folder on macOS and Windows, named for its bundle identifier:
/// `~/Library/Application Support/ca.thurn.beryl` on macOS, `%APPDATA%\ca.thurn.beryl` on
/// Windows. None when the environment names no home folder. It is the folder
/// `beryl_shell` chooses for the installed app, written again here because the host must not
/// depend on the session crates that `beryl_shell` does; a test checks that the two agree.
pub fn installed_base() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(IDENTIFIER))
    } else {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(IDENTIFIER)
        })
    }
}

/// The app's bundle identifier.
const IDENTIFIER: &str = "ca.thurn.beryl";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_base_is_the_shells() {
        let default = beryl_shell::Profile::default();
        let shell = beryl_shell::Dirs::for_installed_app(&default).map(|dirs| dirs.data);
        assert_eq!(installed_base(), shell);
    }

    #[test]
    fn paths_are_under_the_update_folder() {
        let layout = Layout::new(Path::new("data"));
        let root = Path::new("data").join("update");
        assert_eq!(layout.current_file(), root.join("current.json"));
        assert_eq!(layout.version("abc"), root.join("versions").join("abc"));
        assert_eq!(layout.stored("f00"), root.join("store").join("f00"));
        assert_eq!(layout.partial("f00"), root.join("staging").join("f00.part"));
    }

    #[test]
    fn names_never_leave_the_folder() {
        assert!(is_name("0123abcdef"));
        for bad in ["", "..", "a/b", "a\\b", "C:", "a.b", &"a".repeat(129)] {
            assert!(!is_name(bad), "{bad:?}");
        }
    }
}
