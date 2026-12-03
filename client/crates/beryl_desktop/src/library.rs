//! Which library the host loads, and the folder of that version's files. A release host runs
//! the version `update/current.json` names, or the seed the installed app carries, as
//! `beryl_update::select` chooses. A test build may name a library with `--library` instead.

use std::path::{Path, PathBuf};

use beryl_update::manifest::parse;
use beryl_update::{Choice, Current, Layout, Seed, Version, select};

use crate::ffi::INTERFACE_MAJOR;

/// The library's file name in every version.
#[cfg(target_os = "macos")]
pub const LIBRARY: &str = "libberyl_game.dylib";
#[cfg(not(target_os = "macos"))]
pub const LIBRARY: &str = "beryl_game.dll";

/// A version to run: its library, and the folder of its files (`BerylConfig.version_dir`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub library: PathBuf,
    pub version_dir: Option<PathBuf>,
}

/// Where the installed app keeps its seed version, given the host executable at `exe`. On
/// macOS the library is in `Beryl.app/Contents/Frameworks` and its files in
/// `Contents/Resources/seed`; on Windows both are in `seed\` beside `Beryl.exe`.
pub fn seed(exe: &Path) -> Located {
    let beside = exe.parent().unwrap_or(Path::new("."));
    if cfg!(target_os = "macos") {
        let contents = beside.parent().unwrap_or(beside);
        Located {
            library: contents.join("Frameworks").join(LIBRARY),
            version_dir: Some(contents.join("Resources").join("seed")),
        }
    } else {
        let seed = beside.join("seed");
        Located {
            library: seed.join(LIBRARY),
            version_dir: Some(seed),
        }
    }
}

/// The version to run from the update folder under `data` and the seed: the version
/// `current.json` names when it is complete, of this host's interface and not older than the
/// seed, else the seed.
pub fn locate(data: &Path, seed: Located) -> Located {
    let layout = Layout::new(data);
    let serial = seed
        .version_dir
        .as_deref()
        .and_then(|dir| std::fs::read(dir.join("manifest.json")).ok())
        .and_then(|bytes| parse(&bytes).ok())
        .map_or(0, |manifest| manifest.serial);
    let choice = select(
        Current::read(&layout.current_file()),
        &Seed { serial },
        |sha| version(&layout, sha),
    );
    match choice {
        Choice::Current(current) => {
            let dir = layout.version(&current.current);
            Located {
                library: dir.join(LIBRARY),
                version_dir: Some(dir),
            }
        }
        Choice::Seed(reason) => {
            if !matches!(reason, beryl_update::Reason::NoFile) {
                eprintln!("running the seed version: {reason:?}");
            }
            seed
        }
    }
}

/// Whether the version `sha` in `layout` is complete and runs with this host.
fn version(layout: &Layout, sha: &str) -> Version {
    if !layout.is_complete(sha) || !layout.version(sha).join(LIBRARY).is_file() {
        return Version::Missing;
    }
    let manifest = std::fs::read(layout.manifest(sha))
        .ok()
        .and_then(|bytes| parse(&bytes).ok());
    match manifest {
        Some(manifest) if manifest.interface[0] == INTERFACE_MAJOR => Version::Ready,
        _ => Version::Incompatible,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seed_is_inside_the_bundle_or_beside_the_host() {
        let base = Path::new("/apps/Beryl.app/Contents/MacOS/Beryl");
        let found = seed(base);
        if cfg!(target_os = "macos") {
            assert_eq!(
                found.library,
                Path::new("/apps/Beryl.app/Contents/Frameworks").join(LIBRARY)
            );
            assert_eq!(
                found.version_dir.as_deref(),
                Some(Path::new("/apps/Beryl.app/Contents/Resources/seed"))
            );
        } else {
            let dir = Path::new("/apps/Beryl.app/Contents/MacOS/seed");
            assert_eq!(found.library, dir.join(LIBRARY));
            assert_eq!(found.version_dir.as_deref(), Some(dir));
        }
    }

    #[test]
    fn with_no_update_folder_the_seed_runs() {
        let data = std::env::temp_dir().join(format!("beryl-desktop-{}", std::process::id()));
        let seed = Located {
            library: PathBuf::from("seed-library"),
            version_dir: None,
        };
        assert_eq!(locate(&data, seed.clone()), seed);
    }
}
