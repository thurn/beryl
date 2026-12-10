//! Verifying an installed version on disk before the host loads its library, and resolving
//! anchored paths without following symbolic links or Windows reparse points.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::confined;
use crate::key::Keys;
use crate::manifest::{self, Manifest, Refusal};
use crate::paths::{Layout, MANIFEST, MANIFEST_SIG, is_name};
use crate::select::Version;

/// The largest manifest or signature file accepted from disk. A real manifest is a few kilobytes.
pub(crate) const MAX_MANIFEST_BYTES: u64 = 1 << 20;

/// Read buffer size when streaming a file into SHA-256.
const HASH_BUFFER: usize = 64 << 10;

/// The platform name of this build in a manifest (`macos-arm64`, `windows-x64` or `linux-x64`),
/// or `None` on a platform that has no updates.
pub fn platform() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-arm64")
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64")
    } else {
        None
    }
}

/// A downloaded version in `update/versions/<sha>/` whose signed manifest, base files, and
/// resolved library path have all been verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedVersion {
    /// The verified manifest.
    pub manifest: Manifest,
    /// The canonicalized `update/versions/<sha>/` folder.
    pub version_dir: PathBuf,
    /// The canonicalized library path inside `version_dir`.
    pub library: PathBuf,
}

/// Why an installed downloaded version failed pre-load verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// The version directory name is not a valid version name.
    InvalidName(String),
    /// The version folder, manifest, signature, or a required base file is missing.
    Missing(String),
    /// The manifest or its signature failed verification.
    Refusal(Refusal),
    /// The manifest's `sha` does not match the version directory name.
    CommitMismatch { directory: String, manifest: String },
    /// The expected library file is not listed in the manifest's `base` group.
    MissingLibrary(String),
    /// A base file's size or SHA-256 does not match the manifest.
    BaseFileMismatch { path: String, reason: String },
    /// A path traverses a symbolic link or reparse point, or resolves outside its container.
    Uncontained(String),
    /// Another filesystem error prevented verification.
    Io(String),
}

impl VerifyError {
    /// Maps this verification failure to the [`Version`] status used by version selection.
    pub fn version_status(&self) -> Version {
        match self {
            VerifyError::InvalidName(_) | VerifyError::Missing(_) => Version::Missing,
            VerifyError::Refusal(_)
            | VerifyError::CommitMismatch { .. }
            | VerifyError::MissingLibrary(_)
            | VerifyError::BaseFileMismatch { .. }
            | VerifyError::Uncontained(_)
            | VerifyError::Io(_) => Version::Incompatible,
        }
    }
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerifyError::InvalidName(sha) => write!(f, "{sha:?} is not a valid version name"),
            VerifyError::Missing(what) => write!(f, "installed version is incomplete: {what}"),
            VerifyError::Refusal(refusal) => write!(f, "{refusal}"),
            VerifyError::CommitMismatch {
                directory,
                manifest,
            } => write!(
                f,
                "manifest commit {manifest:?} does not match version directory {directory:?}"
            ),
            VerifyError::MissingLibrary(library) => {
                write!(f, "manifest does not list {library:?} as a base file")
            }
            VerifyError::BaseFileMismatch { path, reason } => {
                write!(f, "base file {path:?} failed verification: {reason}")
            }
            VerifyError::Uncontained(detail) => write!(f, "path containment failed: {detail}"),
            VerifyError::Io(detail) => write!(f, "could not verify installed version: {detail}"),
        }
    }
}

/// Verifies an installed downloaded version `sha` under `layout`:
///
/// 1. Reads and checks its signed manifest with [`verify_installed_manifest`].
/// 2. Checks that the manifest's `platform` matches `platform` and its interface major matches
///    `interface_major`.
/// 3. Requires `expected_library` to appear as a `base` file in the manifest.
/// 4. Verifies every `base` file's regular-file status, size, and SHA-256 without following links.
/// 5. Resolves the library path inside `update/versions/<sha>/` and returns the canonicalized
///    version directory and library path.
///
/// # Errors
///
/// Returns [`VerifyError`] if any check fails.
pub fn verify_installed_version(
    layout: &Layout,
    sha: &str,
    keys: &Keys,
    platform: &str,
    interface_major: u32,
    expected_library: &str,
) -> Result<VerifiedVersion, VerifyError> {
    let (manifest, version_dir) = installed_manifest(layout, sha, keys)?;
    manifest::check_platform(&manifest, platform).map_err(VerifyError::Refusal)?;
    manifest::check_interface(&manifest, interface_major).map_err(VerifyError::Refusal)?;
    if !manifest
        .files
        .iter()
        .any(|file| file.group == "base" && file.path == expected_library)
    {
        return Err(VerifyError::MissingLibrary(expected_library.to_owned()));
    }

    for file in manifest.files.iter().filter(|file| file.group == "base") {
        let rel = Layout::version_rel(sha, &file.path);
        match verify_confined(layout, &rel, file.size, &file.sha256) {
            Ok(true) => {}
            Ok(false) => {
                return Err(VerifyError::BaseFileMismatch {
                    path: file.path.clone(),
                    reason: "missing or size/SHA-256 mismatch".into(),
                });
            }
            Err(error) => return Err(classify_io(&file.path, &error)),
        }
    }

    let library_rel = Layout::version_rel(sha, expected_library);
    let library = layout
        .resolve_file_confined(&library_rel)
        .map_err(|error| classify_io(expected_library, &error))?;
    if !library.starts_with(&version_dir) {
        return Err(VerifyError::Uncontained(format!(
            "{} resolves outside {}",
            library.display(),
            version_dir.display()
        )));
    }

    Ok(VerifiedVersion {
        manifest,
        version_dir,
        library,
    })
}

/// Reads the signed manifest of the installed version `sha` under `layout`, without checking
/// that the version suits this build or that its files are intact. Cleanup uses it to learn
/// which stored files a kept version lists, including a version this build cannot run.
///
/// 1. Confirms `sha` is a valid version name and `update/versions/<sha>/` is a contained
///    directory with no symbolic links or reparse points in the update tree.
/// 2. Reads `manifest.json` and `manifest.sig` without following links and verifies the Ed25519
///    minisign signature against `keys`.
/// 3. Parses the manifest and checks that its `sha` matches `sha`, all file paths are safe, and
///    all file hashes are valid SHA-256 hex strings. It also checks the manifest's own
///    revocations.
///
/// # Errors
///
/// Returns [`VerifyError`] if any check fails.
pub fn verify_installed_manifest(
    layout: &Layout,
    sha: &str,
    keys: &Keys,
) -> Result<Manifest, VerifyError> {
    installed_manifest(layout, sha, keys).map(|(manifest, _)| manifest)
}

/// [`verify_installed_manifest`], also returning the canonicalized version folder.
fn installed_manifest(
    layout: &Layout,
    sha: &str,
    keys: &Keys,
) -> Result<(Manifest, PathBuf), VerifyError> {
    if !is_name(sha) {
        return Err(VerifyError::InvalidName(sha.to_owned()));
    }
    let versions_root = layout
        .resolve_dir_confined(Path::new("versions"))
        .map_err(|error| classify_io("versions", &error))?;
    let version_dir = layout
        .resolve_dir_confined(&Path::new("versions").join(sha))
        .map_err(|error| classify_io(sha, &error))?;
    if !version_dir.starts_with(&versions_root)
        || version_dir.parent() != Some(versions_root.as_path())
    {
        return Err(VerifyError::Uncontained(format!(
            "{} resolves outside {}",
            version_dir.display(),
            versions_root.display()
        )));
    }

    let manifest_rel = Layout::version_rel(sha, MANIFEST);
    let sig_rel = Layout::version_rel(sha, MANIFEST_SIG);
    let manifest_bytes = layout
        .read_confined_capped(&manifest_rel, MAX_MANIFEST_BYTES)
        .map_err(|error| classify_io(MANIFEST, &error))?;
    let sig_bytes = layout
        .read_confined_capped(&sig_rel, MAX_MANIFEST_BYTES)
        .map_err(|error| classify_io(MANIFEST_SIG, &error))?;

    manifest::verify(&manifest_bytes, &sig_bytes, keys).map_err(VerifyError::Refusal)?;
    let manifest = manifest::parse(&manifest_bytes).map_err(VerifyError::Refusal)?;
    if !is_name(&manifest.sha) || manifest.sha != sha {
        return Err(VerifyError::CommitMismatch {
            directory: sha.to_owned(),
            manifest: manifest.sha,
        });
    }
    manifest::check_paths(&manifest).map_err(VerifyError::Refusal)?;
    manifest::check_not_bad(&manifest, &[]).map_err(VerifyError::Refusal)?;
    if let Some(file) = manifest.files.iter().find(|file| !is_sha256(&file.sha256)) {
        return Err(VerifyError::Refusal(Refusal::Malformed(format!(
            "bad hash {:?}",
            file.sha256
        ))));
    }
    Ok((manifest, version_dir))
}

/// Resolves an existing regular file at `relative` under `anchor_dir` without following symbolic
/// links or Windows reparse points at `anchor_dir`'s leaf or any component of `relative`, and
/// checks that the canonicalized file path stays inside the canonicalized `anchor_dir`.
///
/// # Errors
///
/// When the anchor or file is missing, is not a regular file/directory, traverses a link or
/// reparse point, or resolves outside `anchor_dir`.
pub fn resolve_anchored_file(anchor_dir: &Path, relative: &Path) -> io::Result<PathBuf> {
    confined::resolve_file(anchor_dir, relative)
}

/// Resolves an existing directory at `relative` under `anchor_dir` (or `anchor_dir` itself when
/// `relative` is empty) without following symbolic links or Windows reparse points at
/// `anchor_dir`'s leaf or any component of `relative`, and checks containment.
///
/// # Errors
///
/// When the directory is missing, traverses a link or reparse point, or resolves outside
/// `anchor_dir`.
pub fn resolve_anchored_dir(anchor_dir: &Path, relative: &Path) -> io::Result<PathBuf> {
    confined::resolve_dir(anchor_dir, relative)
}

/// Reads an existing regular file at `relative` under `anchor_dir` without following symbolic
/// links or Windows reparse points, refusing files larger than [`MAX_MANIFEST_BYTES`].
///
/// # Errors
///
/// When the file is missing, oversized, traverses a link or reparse point, or cannot be read.
pub fn read_anchored_file(anchor_dir: &Path, relative: &Path) -> io::Result<Vec<u8>> {
    confined::read_bytes_capped(anchor_dir, relative, MAX_MANIFEST_BYTES)
}

/// Classifies an I/O error from confined operations into a [`VerifyError`].
fn classify_io(what: &str, error: &io::Error) -> VerifyError {
    match error.kind() {
        io::ErrorKind::NotFound => VerifyError::Missing(format!("{what} is missing")),
        io::ErrorKind::InvalidInput => VerifyError::Uncontained(error.to_string()),
        _ => VerifyError::Io(format!("{what}: {error}")),
    }
}

/// Whether `text` is a SHA-256 in lowercase hex.
pub(crate) fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Verifies that `rel` under `layout` is a regular file (without traversing links or reparse
/// points) whose size is `expected_size` and whose SHA-256 is `expected_sha256`.
///
/// Returns `Ok(false)` when the file is missing or its size or hash differs. Returns `Err` when
/// an update-controlled path traverses a link/reparse point, is not a regular file, or cannot be
/// read.
pub(crate) fn verify_confined(
    layout: &Layout,
    rel: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> io::Result<bool> {
    let meta = match layout.metadata_confined(rel) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if !meta.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", rel.display()),
        ));
    }
    if meta.len() != expected_size {
        return Ok(false);
    }
    let (size, hash) = hash_confined(layout, rel)?;
    Ok(size == expected_size && hash == expected_sha256)
}

/// The byte length and SHA-256 (in lowercase hex) of `rel` under `layout`, opened without
/// following links or reparse points.
pub(crate) fn hash_confined(layout: &Layout, rel: &Path) -> io::Result<(u64, String)> {
    let mut file = layout.open_read_confined(rel)?;
    hash_open(&mut file)
}

/// The byte length and SHA-256 (in lowercase hex) of an already-opened file.
pub(crate) fn hash_open(file: &mut File) -> io::Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; HASH_BUFFER];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        hasher.update(&buffer[..read]);
    }
    Ok((total, hex(&hasher.finalize())))
}

/// The SHA-256 of `bytes`, in lowercase hex.
#[cfg(feature = "updater")]
pub(crate) fn hash_bytes(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// `bytes` in lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0xf)]));
    }
    text
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ed25519_dalek::{Signer, SigningKey};

    use super::*;
    use crate::key::{ALGORITHM, PublicKey, encode_base64};
    use crate::manifest::File as ManifestFile;

    const COMMENT: &str = "timestamp:1764669600\tfile:manifest.json";
    const PLATFORM: &str = "macos-arm64";
    const LIBRARY: &str = "libvellum_game.dylib";
    const SHA: &str = "1111111111111111111111111111111111111111";

    struct TestKey {
        id: [u8; 8],
        key: SigningKey,
    }

    impl TestKey {
        fn new(seed: u8) -> TestKey {
            TestKey {
                id: [seed; 8],
                key: SigningKey::from_bytes(&[seed; 32]),
            }
        }

        fn keys(&self) -> Keys {
            let mut bytes = ALGORITHM.to_vec();
            bytes.extend(self.id);
            bytes.extend(self.key.verifying_key().to_bytes());
            let text = format!("untrusted comment: test key\n{}\n", encode_base64(&bytes));
            Keys::one(PublicKey::parse(&text).unwrap())
        }

        fn sign(&self, message: &[u8]) -> Vec<u8> {
            let signature = self.key.sign(message).to_bytes();
            let mut blob = ALGORITHM.to_vec();
            blob.extend(self.id);
            blob.extend(signature);
            let mut covered = signature.to_vec();
            covered.extend_from_slice(COMMENT.as_bytes());
            let global = self.key.sign(&covered).to_bytes();
            format!(
                "untrusted comment: test sig\n{}\ntrusted comment: {COMMENT}\n{}\n",
                encode_base64(&blob),
                encode_base64(&global)
            )
            .into_bytes()
        }
    }

    fn write_signed_version(
        layout: &Layout,
        dir_sha: &str,
        manifest_sha: &str,
        platform: &str,
        interface_major: u32,
        key: &TestKey,
        files: &[(&str, &[u8], &str)],
    ) {
        let dir = layout.version(dir_sha);
        fs::create_dir_all(&dir).unwrap();
        let mut entries = Vec::new();
        for &(rel, contents, group) in files {
            let path = dir.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, contents).unwrap();
            entries.push(ManifestFile {
                path: rel.to_owned(),
                sha256: hex(&Sha256::digest(contents)),
                size: contents.len() as u64,
                group: group.to_owned(),
            });
        }
        let manifest = Manifest {
            format: crate::MANIFEST_FORMAT,
            serial: 7,
            sha: manifest_sha.to_owned(),
            built_at: "2026-12-01T00:00:00Z".into(),
            platform: platform.to_owned(),
            interface: [interface_major, 1],
            save_format: 1,
            files: entries,
            bad: Vec::new(),
            host: None,
        };
        let bytes = serde_json::to_vec(&manifest).unwrap();
        fs::write(layout.signature(dir_sha), key.sign(&bytes)).unwrap();
        fs::write(layout.manifest(dir_sha), bytes).unwrap();
    }

    #[test]
    fn verifies_a_complete_signed_version_and_ignores_optional_files() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let key = TestKey::new(7);
        let optional_contents = b"optional-data";
        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            1,
            &key,
            &[
                (LIBRARY, b"library-bytes", "base"),
                ("assets/card-store.tsv", b"cards", "base"),
                ("assets/ja.pack", optional_contents, "cards-ja"),
            ],
        );
        // Optional files do not need to be present for base verification to succeed.
        fs::remove_file(layout.version(SHA).join("assets/ja.pack")).unwrap();

        let verified =
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY).unwrap();
        assert_eq!(verified.manifest.sha, SHA);
        assert_eq!(verified.manifest.serial, 7);
        assert!(verified.library.starts_with(&verified.version_dir));
        assert_eq!(
            verified.library,
            fs::canonicalize(layout.version(SHA).join(LIBRARY)).unwrap()
        );
    }

    #[test]
    fn an_installed_host_ignores_the_host_field_and_group() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let key = TestKey::new(9);
        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            1,
            &key,
            &[
                (LIBRARY, b"library-bytes", "base"),
                (
                    "host/Vellum.app/Contents/MacOS/vellum_desktop",
                    b"host",
                    "host",
                ),
            ],
        );
        // Rewrite the manifest with the `host` field, signed again.
        let mut manifest = verify_installed_manifest(&layout, SHA, &key.keys()).unwrap();
        manifest.host = Some(crate::manifest::HostRelease {
            serial: 8,
            commit: SHA.to_owned(),
            interface: [1, 7],
        });
        let bytes = serde_json::to_vec(&manifest).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("\"host\":{"));
        fs::write(layout.signature(SHA), key.sign(&bytes)).unwrap();
        fs::write(layout.manifest(SHA), bytes).unwrap();
        // The host group's file was never downloaded, and verification still passes.
        fs::remove_file(
            layout
                .version(SHA)
                .join("host/Vellum.app/Contents/MacOS/vellum_desktop"),
        )
        .unwrap();

        let verified =
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY).unwrap();
        assert_eq!(verified.manifest.host.unwrap().serial, 8);
    }

    #[test]
    fn refuses_missing_or_invalid_signature_wrong_key_or_no_key() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let key = TestKey::new(1);
        let other = TestKey::new(2);
        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            1,
            &key,
            &[(LIBRARY, b"lib", "base")],
        );

        assert!(matches!(
            verify_installed_version(&layout, SHA, &Keys::default(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Refusal(Refusal::NoKey))
        ));
        assert!(matches!(
            verify_installed_version(&layout, SHA, &other.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Refusal(Refusal::KeyId))
        ));

        fs::write(layout.signature(SHA), b"not a signature").unwrap();
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Refusal(Refusal::SignatureLayout))
        ));

        fs::remove_file(layout.signature(SHA)).unwrap();
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Missing(_))
        ));
    }

    #[test]
    fn refuses_mismatched_commit_platform_interface_or_unlisted_library() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let key = TestKey::new(3);
        let other_sha = "2222222222222222222222222222222222222222";
        write_signed_version(
            &layout,
            SHA,
            other_sha,
            PLATFORM,
            1,
            &key,
            &[(LIBRARY, b"lib", "base")],
        );
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::CommitMismatch { .. })
        ));

        write_signed_version(
            &layout,
            SHA,
            SHA,
            "windows-x64",
            1,
            &key,
            &[(LIBRARY, b"lib", "base")],
        );
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Refusal(Refusal::Platform(_)))
        ));

        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            2,
            &key,
            &[(LIBRARY, b"lib", "base")],
        );
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Refusal(Refusal::Interface { .. }))
        ));

        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            1,
            &key,
            &[(LIBRARY, b"lib", "optional")],
        );
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::MissingLibrary(_))
        ));
    }

    #[test]
    fn refuses_incomplete_or_altered_base_files() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let key = TestKey::new(4);
        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            1,
            &key,
            &[
                (LIBRARY, b"library-bytes", "base"),
                ("card-store.tsv", b"cards", "base"),
            ],
        );

        // Alter a base file.
        fs::write(layout.version(SHA).join("card-store.tsv"), b"CARDS").unwrap();
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::BaseFileMismatch { .. })
        ));

        // Remove a base file.
        fs::remove_file(layout.version(SHA).join("card-store.tsv")).unwrap();
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::BaseFileMismatch { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_escape_in_version_or_anchor() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let outside_lib = outside.path().join(LIBRARY);
        fs::write(&outside_lib, b"library-bytes").unwrap();

        let layout = Layout::new(dir.path());
        let key = TestKey::new(5);
        write_signed_version(
            &layout,
            SHA,
            SHA,
            PLATFORM,
            1,
            &key,
            &[(LIBRARY, b"library-bytes", "base")],
        );

        let installed_lib = layout.version(SHA).join(LIBRARY);
        fs::remove_file(&installed_lib).unwrap();
        symlink(&outside_lib, &installed_lib).unwrap();
        assert!(matches!(
            verify_installed_version(&layout, SHA, &key.keys(), PLATFORM, 1, LIBRARY),
            Err(VerifyError::Uncontained(_))
        ));

        // Anchored seed file symlinked outside its anchor directory is refused.
        let anchor = dir.path().join("Frameworks");
        fs::create_dir_all(&anchor).unwrap();
        symlink(&outside_lib, anchor.join(LIBRARY)).unwrap();
        assert!(resolve_anchored_file(&anchor, Path::new(LIBRARY)).is_err());
    }
}
