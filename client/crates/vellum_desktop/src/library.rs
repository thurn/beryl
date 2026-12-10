//! Which library the host loads, and pre-load verification of downloaded versions and the
//! packaged seed.
//!
//! Startup, in-process swap, reload, and fallback all route through [`Validator::validate`],
//! which is the only production way to construct a [`ValidatedLibrary`] for [`crate::ffi::Api::load`].
//! Downloaded versions must carry a valid minisign signature, matching platform, interface major
//! and directory commit, verified `base` files including the expected library, and a contained
//! resolved path under `update/versions/<sha>/`. The packaged seed must resolve inside its
//! platform-specific install directories (`Contents/Frameworks` and `Contents/Resources/seed` on
//! macOS, `seed\` beside the host on Windows).

use std::io;
use std::path::{Path, PathBuf};

use vellum_update::manifest::parse;
use vellum_update::paths::MANIFEST;
use vellum_update::verify::{
    platform, read_anchored_file, resolve_anchored_dir, resolve_anchored_file,
    verify_installed_manifest, verify_installed_version,
};
use vellum_update::{Keys, Layout, VerifyError, Version};

use crate::ffi::INTERFACE_MAJOR;
use crate::guard::SeedFacts;

/// The library's file name in every version.
#[cfg(target_os = "macos")]
pub const LIBRARY: &str = "libvellum_game.dylib";
#[cfg(target_os = "linux")]
pub const LIBRARY: &str = "libvellum_game.so";
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub const LIBRARY: &str = "vellum_game.dll";

/// Fallback platform string used only by unit tests on hosts without desktop updates.
#[cfg(any(test, feature = "test-hooks"))]
const TEST_PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos-arm64"
} else if cfg!(target_os = "linux") {
    "linux-x64"
} else {
    "windows-x64"
};

/// A version to run: its library, and the folder of its files (`VellumConfig.version_dir`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub library: PathBuf,
    pub version_dir: Option<PathBuf>,
}

/// The platform-specific install directories that anchor the packaged seed:
/// on macOS, `Contents/Frameworks` for the library and `Contents/Resources/seed` for its files;
/// on Windows, `seed\` beside the host executable for both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedAnchor {
    pub library_dir: PathBuf,
    pub version_dir: PathBuf,
}

impl SeedAnchor {
    /// The expected paths of the seed under this anchor.
    #[cfg(test)]
    pub fn located(&self) -> Located {
        Located {
            library: self.library_dir.join(LIBRARY),
            version_dir: Some(self.version_dir.clone()),
        }
    }
}

/// Where a library to load comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A downloaded version in `update/versions/<sha>/`.
    Version(String),
    /// The packaged seed anchored to the host executable's install directories.
    Seed(SeedAnchor),
    /// An explicit library path injected by `test-hooks` (`--library`).
    #[cfg(feature = "test-hooks")]
    Explicit(PathBuf),
}

/// A library path that has passed pre-load validation and is ready for [`crate::ffi::Api::load`].
/// Production builds can only construct this through [`Validator::validate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedLibrary {
    library: PathBuf,
    version_dir: Option<PathBuf>,
    commit: Option<String>,
    serial: Option<u64>,
}

impl ValidatedLibrary {
    /// The resolved library path to pass to the OS loader.
    pub fn library(&self) -> &Path {
        &self.library
    }

    /// The resolved version directory for `VellumConfig.version_dir`.
    pub fn version_dir(&self) -> Option<&Path> {
        self.version_dir.as_deref()
    }

    /// The verified commit from the manifest, when known.
    pub fn commit(&self) -> Option<&str> {
        self.commit.as_deref()
    }

    /// The serial from the manifest, when known.
    #[cfg(test)]
    pub fn serial(&self) -> Option<u64> {
        self.serial
    }

    /// The resolved [`Located`] paths.
    pub fn located(&self) -> Located {
        Located {
            library: self.library.clone(),
            version_dir: self.version_dir.clone(),
        }
    }

    /// Constructs a [`ValidatedLibrary`] for an explicit test path. Never available in shipped
    /// builds.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn for_test_path(library: PathBuf, version_dir: Option<PathBuf>) -> ValidatedLibrary {
        ValidatedLibrary {
            library,
            version_dir,
            commit: None,
            serial: None,
        }
    }
}

/// The shared pre-load validator used by startup, launch guard, swap, reload, and fallback.
#[derive(Clone, Debug)]
pub struct Validator {
    layout: Layout,
    keys: Keys,
    platform: Option<&'static str>,
    interface_major: u32,
}

impl Validator {
    /// The production validator: uses the compiled release keys, this build's platform, and
    /// [`INTERFACE_MAJOR`].
    pub fn production(layout: Layout) -> Validator {
        Validator {
            layout,
            keys: Keys::compiled(),
            platform: platform(),
            interface_major: INTERFACE_MAJOR,
        }
    }

    /// A validator with injected signing `keys`, for tests and `test-hooks` builds only.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn with_keys(layout: Layout, keys: Keys) -> Validator {
        Validator {
            layout,
            keys,
            platform: Some(platform().unwrap_or(TEST_PLATFORM)),
            interface_major: INTERFACE_MAJOR,
        }
    }

    /// The update folder layout this validator inspects.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Validates `source` before it may be passed to [`crate::ffi::Api::load`].
    pub fn validate(&self, source: &Source) -> Result<ValidatedLibrary, String> {
        match source {
            Source::Version(sha) => self.validate_version(sha),
            Source::Seed(anchor) => validate_seed(anchor),
            #[cfg(feature = "test-hooks")]
            Source::Explicit(path) => Ok(ValidatedLibrary::for_test_path(path.clone(), None)),
        }
    }

    /// Whether the downloaded version `sha` in `layout` passes full pre-load verification.
    pub fn version_status(&self, sha: &str) -> Version {
        let Some(platform) = self.platform else {
            return Version::Incompatible;
        };
        match verify_installed_version(
            &self.layout,
            sha,
            &self.keys,
            platform,
            self.interface_major,
            LIBRARY,
        ) {
            Ok(_) => Version::Ready,
            Err(error) => {
                eprintln!("guard: version {sha} failed verification: {error}");
                error.version_status()
            }
        }
    }

    /// The SHA-256 hashes of every file the downloaded version `sha` lists, from its signed
    /// manifest. It does not check that this build can run the version or that its files are
    /// intact, since cleanup needs the files of every kept version.
    pub fn manifest_files(&self, sha: &str) -> Result<Vec<String>, VerifyError> {
        let manifest = verify_installed_manifest(&self.layout, sha, &self.keys)?;
        Ok(manifest.files.into_iter().map(|file| file.sha256).collect())
    }

    /// Validates a downloaded version `sha` under `update/versions/<sha>/`.
    fn validate_version(&self, sha: &str) -> Result<ValidatedLibrary, String> {
        let Some(platform) = self.platform else {
            return Err("downloaded updates are not supported on this platform".into());
        };
        let verified = verify_installed_version(
            &self.layout,
            sha,
            &self.keys,
            platform,
            self.interface_major,
            LIBRARY,
        )
        .map_err(|error| format!("version {sha} failed verification: {error}"))?;
        if vellum_update::Current::read(&self.layout.current_file())?
            .is_some_and(|current| current.is_bad(sha))
        {
            return Err(format!("version {sha} is marked bad"));
        }
        Ok(ValidatedLibrary {
            library: verified.library,
            version_dir: Some(verified.version_dir),
            commit: Some(verified.manifest.sha),
            serial: Some(verified.manifest.serial),
        })
    }
}

/// Where the installed app keeps its seed version, given the host executable at `exe`. On
/// macOS the library is in `Vellum.app/Contents/Frameworks` and its files in
/// `Contents/Resources/seed`; on Windows and Linux both are in `seed/` beside the host.
pub fn seed_anchor(exe: &Path) -> SeedAnchor {
    let beside = exe.parent().unwrap_or(Path::new("."));
    if cfg!(target_os = "macos") {
        let contents = beside.parent().unwrap_or(beside);
        SeedAnchor {
            library_dir: contents.join("Frameworks"),
            version_dir: contents.join("Resources").join("seed"),
        }
    } else {
        let seed = beside.join("seed");
        SeedAnchor {
            library_dir: seed.clone(),
            version_dir: seed,
        }
    }
}

/// What the seed's manifest in `anchor` says of it: its serial and commit, read without
/// following symbolic links or reparse points.
pub fn seed_facts(anchor: &SeedAnchor) -> SeedFacts {
    let manifest = read_anchored_file(&anchor.version_dir, Path::new(MANIFEST))
        .ok()
        .and_then(|bytes| parse(&bytes).ok());
    SeedFacts {
        serial: manifest.as_ref().map_or(0, |manifest| manifest.serial),
        sha: manifest.map(|manifest| manifest.sha),
    }
}

/// Validates the packaged seed against its platform-specific install directories, rejecting any
/// symbolic link, reparse point, or library path that resolves outside its anchor.
fn validate_seed(anchor: &SeedAnchor) -> Result<ValidatedLibrary, String> {
    let library =
        resolve_anchored_file(&anchor.library_dir, Path::new(LIBRARY)).map_err(|error| {
            format!(
                "seed library in {} failed anchor verification: {error}",
                anchor.library_dir.display()
            )
        })?;
    let version_dir = if anchor.version_dir == anchor.library_dir {
        Some(
            resolve_anchored_dir(&anchor.version_dir, Path::new("")).map_err(|error| {
                format!(
                    "seed folder {} failed anchor verification: {error}",
                    anchor.version_dir.display()
                )
            })?,
        )
    } else {
        match std::fs::symlink_metadata(&anchor.version_dir) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(format!(
                    "seed folder {} could not be inspected: {error}",
                    anchor.version_dir.display()
                ));
            }
            Ok(_) => {
                let resolved =
                    match (anchor.version_dir.parent(), anchor.version_dir.file_name()) {
                        (Some(parent), Some(name)) => resolve_anchored_dir(parent, Path::new(name)),
                        _ => resolve_anchored_dir(&anchor.version_dir, Path::new("")),
                    }
                    .map_err(|error| {
                        format!(
                            "seed folder {} failed anchor verification: {error}",
                            anchor.version_dir.display()
                        )
                    })?;
                Some(resolved)
            }
        }
    };
    let facts = version_dir
        .as_deref()
        .and_then(|dir| read_anchored_file(dir, Path::new(MANIFEST)).ok())
        .and_then(|bytes| parse(&bytes).ok());
    Ok(ValidatedLibrary {
        library,
        version_dir,
        commit: facts.as_ref().map(|manifest| manifest.sha.clone()),
        serial: facts.map(|manifest| manifest.serial),
    })
}

#[cfg(test)]
mod tests {
    /// Installed hosts load the library by these file names and read the `"commit"` key of
    /// `vellum_build_info`, and a library update cannot change an installed host, so a change
    /// needs a new installer for every tester.
    #[test]
    fn the_library_file_names_and_build_info_key_are_frozen() {
        let expected = if cfg!(target_os = "macos") {
            "libvellum_game.dylib"
        } else if cfg!(target_os = "linux") {
            "libvellum_game.so"
        } else {
            "vellum_game.dll"
        };
        assert_eq!(LIBRARY, expected);
        assert_eq!(
            crate::swap::build_commit(r#"{"commit":"abc123","save_format":3}"#).as_deref(),
            Some("abc123"),
        );
    }

    use super::*;

    #[test]
    fn the_seed_is_inside_the_bundle_or_beside_the_host() {
        let base = Path::new("/apps/Vellum.app/Contents/MacOS/Vellum");
        let anchor = seed_anchor(base);
        let found = anchor.located();
        if cfg!(target_os = "macos") {
            assert_eq!(
                found.library,
                Path::new("/apps/Vellum.app/Contents/Frameworks").join(LIBRARY)
            );
            assert_eq!(
                found.version_dir.as_deref(),
                Some(Path::new("/apps/Vellum.app/Contents/Resources/seed"))
            );
        } else {
            let dir = Path::new("/apps/Vellum.app/Contents/MacOS/seed");
            assert_eq!(found.library, dir.join(LIBRARY));
            assert_eq!(found.version_dir.as_deref(), Some(dir));
        }
    }

    #[test]
    fn missing_seed_manifest_gives_default_facts() {
        let anchor = SeedAnchor {
            library_dir: PathBuf::from("/nonexistent/vellum-seed-lib"),
            version_dir: PathBuf::from("/nonexistent/vellum-seed-dir"),
        };
        assert_eq!(seed_facts(&anchor), SeedFacts::default());
    }
}
