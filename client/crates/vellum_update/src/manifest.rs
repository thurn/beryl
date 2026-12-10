//! The signed manifest that describes one version for one platform, and the checks the updater
//! makes before it trusts one.
//!
//! A manifest is fetched with a detached minisign signature beside it. The signature uses the
//! legacy algorithm `Ed`, plain Ed25519 over the manifest's bytes:
//!
//! ```text
//! untrusted comment: <anything>
//! base64("Ed" | key id (8 bytes) | signature over the manifest (64 bytes))
//! trusted comment: <text>
//! base64(signature over the 64 signature bytes followed by <text>)
//! ```

use std::fmt;

use ed25519_dalek::Signature;
use serde::{Deserialize, Serialize};

use crate::key::{ALGORITHM, Keys, decode_base64};

/// The manifest format this build reads. A manifest with any other format is refused.
pub const MANIFEST_FORMAT: u32 = 1;

/// One version for one platform: what to download and whether it fits this install.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The manifest's format, [`MANIFEST_FORMAT`].
    pub format: u32,
    /// The release number, which only rises; a rollback is a higher serial naming an older commit.
    pub serial: u64,
    /// The commit the version was built from, which names its folder in `update/versions/`.
    pub sha: String,
    /// When the version was built, in RFC 3339.
    pub built_at: String,
    /// The platform the files are for: `macos-arm64`, `windows-x64` or `linux-x64`.
    pub platform: String,
    /// The library's C interface version, `[major, minor]`.
    pub interface: [u32; 2],
    /// The replay format number the version reads and writes.
    pub save_format: u32,
    /// The files the version is made of.
    pub files: Vec<File>,
    /// Commits no install should run. A running version listed here makes this one urgent.
    #[serde(default)]
    pub bad: Vec<String>,
    /// The installed host that the newest installer carries, when one has been published. The
    /// library reads it to replace an older running host; installed hosts ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<HostRelease>,
}

/// The installed host a manifest offers: files of group `host` make it up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRelease {
    /// The serial of the installer that carried this host, which a running host's seed manifest
    /// also names.
    pub serial: u64,
    /// The commit the host was built from.
    pub commit: String,
    /// The host's C interface version, `[major, minor]`.
    pub interface: [u32; 2],
}

/// One file of a version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Where the file goes in the version's folder, relative, with `/` between components.
    pub path: String,
    /// The SHA-256 of the file's contents in lowercase hex, which also names it on the server.
    pub sha256: String,
    /// The file's length in bytes.
    pub size: u64,
    /// `base` for a file every install needs; another group (`cards-ja`, `font-ja`, ...) is
    /// downloaded only when a setting needs it.
    pub group: String,
}

/// Why a manifest or its signature was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The manifest is not JSON of a [`Manifest`].
    Malformed(String),
    /// The manifest's format is not [`MANIFEST_FORMAT`].
    Format(u32),
    /// No key is compiled in, so nothing verifies.
    NoKey,
    /// The signature file is not four lines of minisign's layout.
    SignatureLayout,
    /// The signature's algorithm tag is not `Ed`.
    Algorithm([u8; 2]),
    /// The signature names a key that is not among the compiled ones.
    KeyId,
    /// The signature does not verify over the manifest's bytes.
    Signature,
    /// The signature over the trusted comment does not verify.
    TrustedComment,
    /// The serial is not higher than the running version's.
    Serial { manifest: u64, current: u64 },
    /// A file's path could write outside the version's folder or is not portable.
    Path(String),
    /// The manifest is for another platform.
    Platform(String),
    /// The library's interface major differs from the host's.
    Interface { manifest: u32, host: u32 },
    /// The manifest's version failed locally or was revoked by a signed manifest.
    Bad(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Malformed(error) => write!(f, "the manifest is malformed: {error}"),
            Refusal::Format(format) => {
                write!(f, "manifest format {format} is not {MANIFEST_FORMAT}")
            }
            Refusal::NoKey => write!(f, "no public key is compiled in"),
            Refusal::SignatureLayout => write!(f, "the signature is not a minisign signature"),
            Refusal::Algorithm(tag) => {
                write!(
                    f,
                    "signature algorithm {:?} is not Ed",
                    String::from_utf8_lossy(tag)
                )
            }
            Refusal::KeyId => write!(f, "the signature is by another key"),
            Refusal::Signature => write!(f, "the signature does not match the manifest"),
            Refusal::TrustedComment => write!(f, "the trusted comment's signature does not match"),
            Refusal::Serial { manifest, current } => {
                write!(
                    f,
                    "serial {manifest} is not higher than the current {current}"
                )
            }
            Refusal::Path(path) => write!(f, "file path {path:?} is not a safe relative path"),
            Refusal::Platform(platform) => write!(f, "the manifest is for {platform}"),
            Refusal::Interface { manifest, host } => {
                write!(f, "interface major {manifest} is not the host's {host}")
            }
            Refusal::Bad(sha) => write!(f, "version {sha} is marked bad"),
        }
    }
}

/// The manifest in `bytes`.
///
/// # Errors
///
/// When `bytes` is not a manifest, or its format is not [`MANIFEST_FORMAT`]. The format is read
/// first, so a newer manifest whose other fields changed is reported as a newer format.
pub fn parse(bytes: &[u8]) -> Result<Manifest, Refusal> {
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }
    let malformed = |error: serde_json::Error| Refusal::Malformed(error.to_string());
    let Format { format } = serde_json::from_slice(bytes).map_err(malformed)?;
    if format != MANIFEST_FORMAT {
        return Err(Refusal::Format(format));
    }
    serde_json::from_slice(bytes).map_err(malformed)
}

/// Checks that `signature`, the text of a minisign signature file, signs exactly
/// `manifest_bytes` with the key in `keys` whose id it names, and that its trusted comment is
/// signed too.
///
/// # Errors
///
/// When `keys` has no key, the signature file is malformed or uses another algorithm or key, or
/// either signature does not verify.
pub fn verify(manifest_bytes: &[u8], signature: &[u8], keys: &Keys) -> Result<(), Refusal> {
    if !keys.can_verify() {
        return Err(Refusal::NoKey);
    }
    let text = std::str::from_utf8(signature).map_err(|_| Refusal::SignatureLayout)?;
    let mut lines = text.lines().map(|line| line.trim_end_matches('\r'));
    let (Some(untrusted), Some(signature_line), Some(trusted), Some(global_line)) =
        (lines.next(), lines.next(), lines.next(), lines.next())
    else {
        return Err(Refusal::SignatureLayout);
    };
    let comment = trusted.strip_prefix("trusted comment: ");
    let (true, Some(comment)) = (untrusted.starts_with("untrusted comment:"), comment) else {
        return Err(Refusal::SignatureLayout);
    };
    if lines.any(|line| !line.is_empty()) {
        return Err(Refusal::SignatureLayout);
    }
    let blob = decode_base64(signature_line).ok_or(Refusal::SignatureLayout)?;
    let Ok::<[u8; 74], _>(blob) = blob.try_into() else {
        return Err(Refusal::SignatureLayout);
    };
    let global = decode_base64(global_line).ok_or(Refusal::SignatureLayout)?;
    let Ok::<[u8; 64], _>(global) = global.try_into() else {
        return Err(Refusal::SignatureLayout);
    };
    let tag = [blob[0], blob[1]];
    if tag != ALGORITHM {
        return Err(Refusal::Algorithm(tag));
    }
    let key = keys.with_id(&blob[2..10]).ok_or(Refusal::KeyId)?;
    let signed: [u8; 64] = blob[10..].try_into().expect("64 bytes");
    key.key
        .verify_strict(manifest_bytes, &Signature::from_bytes(&signed))
        .map_err(|_| Refusal::Signature)?;
    let mut covered = signed.to_vec();
    covered.extend_from_slice(comment.as_bytes());
    key.key
        .verify_strict(&covered, &Signature::from_bytes(&global))
        .map_err(|_| Refusal::TrustedComment)
}

/// Checks that `manifest` is newer than the running version, whose serial is `current`: the
/// serial in `current.json`, or the seed manifest's when there is no `current.json`. Refusing an
/// equal or lower serial stops a server from replaying an old, validly signed manifest.
///
/// # Errors
///
/// When the manifest's serial is not higher than `current`.
pub fn check_serial(manifest: &Manifest, current: u64) -> Result<(), Refusal> {
    if manifest.serial > current {
        Ok(())
    } else {
        Err(Refusal::Serial {
            manifest: manifest.serial,
            current,
        })
    }
}

/// Checks that every file path stays inside the version's folder on every supported platform.
///
/// A path is refused when it is empty, contains non-ASCII or control characters, contains
/// Windows-forbidden characters (`<`, `>`, `:`, `"`, `\`, `|`, `?`, `*`), has an empty, `.`,
/// `..` or overlong (> 255 byte) component, has a component ending in a space or dot (which
/// Windows strips to form an alias), or uses a Windows reserved device name (`CON`, `PRN`,
/// `AUX`, `NUL`, `COM0`–`COM9`, `LPT0`–`LPT9`, with or without an extension). Across all groups,
/// paths also cannot collide case-insensitively, replace or nest under the reserved metadata
/// files (`manifest.json`, `manifest.sig`), or conflict between a file and an ancestor folder.
///
/// # Errors
///
/// For the first path that is refused.
pub fn check_paths(manifest: &Manifest) -> Result<(), Refusal> {
    validate_paths(manifest.files.iter().map(|file| file.path.as_str())).map_err(Refusal::Path)
}

/// Validates a full list of relative file paths for a version folder before any filesystem
/// operation runs. Returns the first invalid or conflicting path on error.
pub(crate) fn validate_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let mut files =
        std::collections::HashSet::from(["manifest.json".to_owned(), "manifest.sig".to_owned()]);
    let mut dirs = std::collections::HashSet::new();
    for path in paths {
        if !is_safe_relative_path(path) {
            return Err(path.to_owned());
        }
        let normalized = path.to_ascii_lowercase();
        if files.contains(&normalized) || dirs.contains(&normalized) {
            return Err(path.to_owned());
        }
        for (index, byte) in normalized.bytes().enumerate() {
            if byte == b'/' {
                let prefix = &normalized[..index];
                if files.contains(prefix) {
                    return Err(path.to_owned());
                }
                dirs.insert(prefix.to_owned());
            }
        }
        files.insert(normalized);
    }
    Ok(())
}

/// Whether `path` is a portable, alias-free relative path with `/` separators.
fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    if path.bytes().any(|byte| {
        !(0x20..=0x7E).contains(&byte)
            || matches!(byte, b'<' | b'>' | b':' | b'"' | b'\\' | b'|' | b'?' | b'*')
    }) {
        return false;
    }
    path.split('/').all(is_safe_component)
}

/// Whether one path component is portable across macOS and Windows without aliasing or naming a
/// Windows device.
fn is_safe_component(component: &str) -> bool {
    if component.is_empty()
        || component.len() > 255
        || matches!(component, "." | "..")
        || component.ends_with([' ', '.'])
    {
        return false;
    }
    let stem = component
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_lowercase();
    let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        );
    !device
}

/// Checks that `manifest` is for `platform`, such as `macos-arm64`.
///
/// # Errors
///
/// When the manifest names another platform.
pub fn check_platform(manifest: &Manifest, platform: &str) -> Result<(), Refusal> {
    if manifest.platform == platform {
        Ok(())
    } else {
        Err(Refusal::Platform(manifest.platform.clone()))
    }
}

/// The highest C interface major whose channel file has no interface suffix.
pub const UNSUFFIXED_MAJOR: u32 = 2;

/// The path, under the update origin, of the manifest that hosts of `interface_major` poll on
/// `channel` for `platform`.
///
/// Hosts of major 2 were installed asking for `channel/<channel>/<platform>.json`, and a host
/// refuses a library of another major, so that file serves major 2 for as long as any such host
/// is installed. Each later major has a file of its own, `<platform>-interface<major>.json`, so
/// that publishing it leaves the hosts of an earlier major something they can still load. The
/// publisher's `manifest.channel_key` follows the same rule.
pub fn channel_path(channel: &str, platform: &str, interface_major: u32) -> String {
    if interface_major <= UNSUFFIXED_MAJOR {
        format!("channel/{channel}/{platform}.json")
    } else {
        format!("channel/{channel}/{platform}-interface{interface_major}.json")
    }
}

/// Checks that the host, whose interface major is `host_major`, can load the manifest's library.
/// The host refuses a library whose major differs from its own in either direction; a higher
/// minor only adds functions and is fine.
///
/// # Errors
///
/// When the majors differ.
pub fn check_interface(manifest: &Manifest, host_major: u32) -> Result<(), Refusal> {
    if manifest.interface[0] == host_major {
        Ok(())
    } else {
        Err(Refusal::Interface {
            manifest: manifest.interface[0],
            host: host_major,
        })
    }
}

/// Checks the target against the install's bad list and the manifest's own revocations.
///
/// # Errors
///
/// When either list contains the manifest's commit.
pub fn check_not_bad(manifest: &Manifest, bad: &[String]) -> Result<(), Refusal> {
    if bad.contains(&manifest.sha) || bad_listed(manifest, &manifest.sha) {
        Err(Refusal::Bad(manifest.sha.clone()))
    } else {
        Ok(())
    }
}

/// Whether `manifest` lists the commit `sha` as one no install should run.
pub fn bad_listed(manifest: &Manifest, sha: &str) -> bool {
    manifest.bad.iter().any(|bad| bad == sha)
}

#[cfg(test)]
mod tests {
    /// Installed hosts depend on these values and cannot be changed by a library update, so a
    /// change needs a new installer for every tester: manifest format 1 (a host refuses any
    /// other), `current.json` format 1 (a host that reads a higher one runs the seed forever),
    /// the 1 MiB manifest limit and the `update/` layout.
    #[test]
    fn the_host_frozen_formats_are_pinned() {
        assert_eq!(MANIFEST_FORMAT, 1);
        assert_eq!(crate::current::FORMAT, 1);
        assert_eq!(crate::verify::MAX_MANIFEST_BYTES, 1 << 20);
        let layout = crate::paths::Layout::new(std::path::Path::new("data"));
        let root = std::path::Path::new("data").join("update");
        assert_eq!(layout.root(), root);
        assert_eq!(layout.current_file(), root.join("current.json"));
        assert_eq!(layout.launches_file(), root.join("launches.json"));
        assert_eq!(layout.versions(), root.join("versions"));
        assert_eq!(
            layout.manifest("abc"),
            root.join("versions").join("abc").join("manifest.json"),
        );
        assert_eq!(
            layout.signature("abc"),
            root.join("versions").join("abc").join("manifest.sig"),
        );
        assert_eq!(layout.store(), root.join("store"));
        assert_eq!(layout.staging(), root.join("staging"));
    }

    use ed25519_dalek::{Signer, SigningKey};

    use super::*;
    use crate::key::{PublicKey, encode_base64};

    /// The trusted comment the fixture's signature carries, in minisign's layout.
    const COMMENT: &str = "timestamp:1764669600\tfile:manifest.json";

    /// The fixture folder, relative to the checkout's root.
    const FIXTURES: &str = "client/crates/vellum_update/tests/fixtures";

    fn fixture(name: &str) -> Vec<u8> {
        vellum_test_files::read(format!("{FIXTURES}/{name}")).unwrap()
    }

    /// A test secret key: the key id and the Ed25519 seed from a file laid out like a minisign
    /// public key file, whose base64 line is `Ed`, the key id (8 bytes) and the seed (32 bytes).
    /// Minisign's own secret key files are encrypted and checksummed with `BLAKE2b`, which a key
    /// that only tests use does not need.
    struct Secret {
        id: [u8; 8],
        key: SigningKey,
    }

    impl Secret {
        fn parse(text: &str) -> Secret {
            let line = text.lines().nth(1).unwrap();
            let bytes = decode_base64(line).unwrap();
            assert_eq!(bytes.len(), 42);
            assert_eq!(bytes[..2], ALGORITHM);
            Secret {
                id: bytes[2..10].try_into().unwrap(),
                key: SigningKey::from_bytes(bytes[10..].try_into().unwrap()),
            }
        }

        fn random(seed: u8) -> Secret {
            Secret {
                id: [seed; 8],
                key: SigningKey::from_bytes(&[seed; 32]),
            }
        }

        fn public(&self) -> String {
            let mut bytes = ALGORITHM.to_vec();
            bytes.extend(self.id);
            bytes.extend(self.key.verifying_key().to_bytes());
            format!(
                "untrusted comment: vellum test public key, which no build trusts\n{}\n",
                encode_base64(&bytes)
            )
        }

        fn keys(&self) -> Keys {
            Keys::one(PublicKey::parse(&self.public()).unwrap())
        }

        /// A minisign signature file of `message` with the legacy algorithm `Ed`.
        fn sign(&self, message: &[u8]) -> Vec<u8> {
            let signature = self.key.sign(message).to_bytes();
            let mut blob = ALGORITHM.to_vec();
            blob.extend(self.id);
            blob.extend(signature);
            let mut covered = signature.to_vec();
            covered.extend_from_slice(COMMENT.as_bytes());
            let global = self.key.sign(&covered).to_bytes();
            format!(
                "untrusted comment: signature from vellum test key\n{}\ntrusted comment: {COMMENT}\n{}\n",
                encode_base64(&blob),
                encode_base64(&global)
            )
            .into_bytes()
        }
    }

    fn test_secret() -> Secret {
        Secret::parse(&String::from_utf8(fixture("test-secret.key")).unwrap())
    }

    fn sample() -> Manifest {
        parse(&fixture("manifest.json")).unwrap()
    }

    /// Writes `public.key` and `manifest.json.sig` from `test-secret.key` and `manifest.json`.
    /// Run it with `--ignored` after changing either; `the_fixture_verifies` then checks them.
    #[test]
    #[ignore = "writes the fixture"]
    fn write_fixture() {
        let secret = test_secret();
        let fixtures = vellum_test_files::root().unwrap().join(FIXTURES);
        std::fs::write(fixtures.join("public.key"), secret.public()).unwrap();
        let signature = secret.sign(&fixture("manifest.json"));
        std::fs::write(fixtures.join("manifest.json.sig"), signature).unwrap();
    }

    #[test]
    fn the_fixture_verifies() {
        let public = String::from_utf8(fixture("public.key")).unwrap();
        let keys = Keys::one(PublicKey::parse(&public).unwrap());
        let manifest = fixture("manifest.json");
        let signature = fixture("manifest.json.sig");
        assert_eq!(verify(&manifest, &signature, &keys), Ok(()));
        assert_eq!(
            public,
            test_secret().public(),
            "public.key is the secret key's"
        );
        assert_eq!(
            test_secret().sign(&manifest),
            signature,
            "Ed25519 is deterministic, so signing again gives the committed signature"
        );
        let parsed = parse(&manifest).unwrap();
        assert_eq!(parsed.serial, 42);
        assert_eq!(parsed.files[0].path, "libvellum_game.dylib");
        assert_eq!(parsed.files[1].group, "cards-ja");
    }

    #[test]
    fn a_changed_manifest_or_signature_is_refused() {
        let secret = test_secret();
        let keys = secret.keys();
        let manifest = fixture("manifest.json");
        let signature = secret.sign(&manifest);
        let mut changed = manifest.clone();
        changed[20] ^= 1;
        assert_eq!(verify(&changed, &signature, &keys), Err(Refusal::Signature));

        // A flipped bit inside the signature's 64 bytes, then inside the trusted comment.
        let text = String::from_utf8(signature.clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut blob = decode_base64(lines[1]).unwrap();
        blob[40] ^= 1;
        let flipped = text.replace(lines[1], &encode_base64(&blob));
        assert_eq!(
            verify(&manifest, flipped.as_bytes(), &keys),
            Err(Refusal::Signature)
        );
        let flipped = text.replace("file:manifest.json", "file:manifest.jsoN");
        assert_eq!(
            verify(&manifest, flipped.as_bytes(), &keys),
            Err(Refusal::TrustedComment)
        );
    }

    #[test]
    fn each_major_after_two_polls_a_file_of_its_own() {
        assert_eq!(
            channel_path("public", "macos-arm64", 2),
            "channel/public/macos-arm64.json"
        );
        assert_eq!(
            channel_path("canary", "windows-x64", 3),
            "channel/canary/windows-x64-interface3.json"
        );
    }

    #[test]
    fn a_signature_by_any_trusted_key_verifies() {
        let manifest = fixture("manifest.json");
        let backup = Secret::random(5);
        let mut keys = test_secret().keys();
        keys.trusted
            .push(PublicKey::parse(&backup.public()).unwrap());
        assert_eq!(verify(&manifest, &backup.sign(&manifest), &keys), Ok(()));
        assert_eq!(
            verify(&manifest, &test_secret().sign(&manifest), &keys),
            Ok(())
        );
    }

    #[test]
    fn a_signature_by_another_key_is_refused() {
        let manifest = fixture("manifest.json");
        let other = Secret::random(9);
        let keys = test_secret().keys();
        assert_eq!(
            verify(&manifest, &other.sign(&manifest), &keys),
            Err(Refusal::KeyId)
        );
        // Another key that claims the trusted key's id.
        let impostor = Secret {
            id: test_secret().id,
            key: other.key,
        };
        assert_eq!(
            verify(&manifest, &impostor.sign(&manifest), &keys),
            Err(Refusal::Signature)
        );
    }

    #[test]
    fn an_unsigned_truncated_or_prehashed_signature_is_refused() {
        let secret = test_secret();
        let keys = secret.keys();
        let manifest = fixture("manifest.json");
        assert_eq!(verify(&manifest, b"", &keys), Err(Refusal::SignatureLayout));
        let signature = secret.sign(&manifest);
        for length in [1, 40, 60, 120, signature.len() - 10] {
            assert_eq!(
                verify(&manifest, &signature[..length], &keys),
                Err(Refusal::SignatureLayout),
                "truncated to {length} bytes"
            );
        }
        // Minisign's default `ED` signs a hash of the message, which this reader refuses.
        let text = String::from_utf8(signature).unwrap();
        let line = text.lines().nth(1).unwrap();
        let mut blob = decode_base64(line).unwrap();
        blob[1] = b'D';
        let prehashed = text.replace(line, &encode_base64(&blob));
        assert_eq!(
            verify(&manifest, prehashed.as_bytes(), &keys),
            Err(Refusal::Algorithm(*b"ED"))
        );
    }

    #[test]
    fn nothing_verifies_without_a_key() {
        let secret = test_secret();
        let manifest = fixture("manifest.json");
        let keys = Keys::default();
        assert_eq!(
            verify(&manifest, &secret.sign(&manifest), &keys),
            Err(Refusal::NoKey)
        );
    }

    #[test]
    fn an_unknown_format_is_refused() {
        let mut value: serde_json::Value =
            serde_json::from_slice(&fixture("manifest.json")).unwrap();
        value["format"] = 2.into();
        value["files"] = "renamed".into();
        assert_eq!(parse(value.to_string().as_bytes()), Err(Refusal::Format(2)));
        assert!(matches!(
            parse(b"{\"format\": 1}"),
            Err(Refusal::Malformed(_))
        ));
    }

    #[test]
    fn a_version_in_the_local_bad_list_is_refused() {
        let manifest = sample();
        assert_eq!(check_not_bad(&manifest, &["0ther".into()]), Ok(()));
        assert_eq!(
            check_not_bad(&manifest, &["0ther".into(), manifest.sha.clone()]),
            Err(Refusal::Bad(manifest.sha.clone()))
        );
    }

    #[test]
    fn a_serial_not_higher_than_the_current_is_refused() {
        let manifest = sample();
        assert_eq!(check_serial(&manifest, 41), Ok(()));
        for current in [42, 43] {
            assert_eq!(
                check_serial(&manifest, current),
                Err(Refusal::Serial {
                    manifest: 42,
                    current
                })
            );
        }
    }

    #[test]
    fn each_unsafe_path_is_refused() {
        let mut manifest = sample();
        assert_eq!(check_paths(&manifest), Ok(()));
        for path in [
            "",
            "/etc/passwd",
            "../outside",
            "cards/../../outside",
            "cards/..",
            "C:/Windows/vellum.dll",
            "C:vellum.dll",
            "cards\\ja.table",
            "cards//ja.table",
            "./vellum.dll",
            "cards/",
            "cards/ja.table.",
            "cards/ja.table ",
            "cards./ja.table",
            "cards /ja.table",
            "cards/ja<1>.table",
            "cards/ja|1.table",
            "cards/caf\u{00e9}.table",
            "cards/bad\x07.table",
            "manifest.json",
            "MANIFEST.JSON",
            "manifest.sig",
            "Manifest.Sig",
            "manifest.json/nested",
            "MANIFEST.SIG/nested",
            "CON",
            "con.txt",
            "cards/NUL.bin",
            "cards/COM1/ja.table",
            "cards/lpt9.dat",
            "AUX .txt",
        ] {
            manifest.files[1].path = path.into();
            assert_eq!(
                check_paths(&manifest),
                Err(Refusal::Path(path.into())),
                "{path:?}"
            );
        }
        let overlong = "a".repeat(256);
        manifest.files[1].path = overlong.clone();
        assert_eq!(check_paths(&manifest), Err(Refusal::Path(overlong)));
    }

    #[test]
    fn path_aliases_and_cross_group_file_dir_conflicts_are_refused() {
        let mut manifest = sample();
        let mut dup = manifest.files[1].clone();
        dup.path = "CARDS/JA.TABLE".into();
        dup.group = "base".into();
        manifest.files.push(dup);
        assert_eq!(
            check_paths(&manifest),
            Err(Refusal::Path("CARDS/JA.TABLE".into()))
        );

        // File in one group conflicts with a directory prefix in another group (both orders).
        let mut dir_conflict = sample();
        let mut conflict = dir_conflict.files[1].clone();
        conflict.path = "CARDS".into();
        conflict.group = "base".into();
        dir_conflict.files.push(conflict);
        assert_eq!(
            check_paths(&dir_conflict),
            Err(Refusal::Path("CARDS".into()))
        );

        let mut reverse = sample();
        reverse.files[0].path = "cards".into();
        assert_eq!(
            check_paths(&reverse),
            Err(Refusal::Path("cards/ja.table".into()))
        );
    }

    #[test]
    fn another_platform_or_interface_major_is_refused() {
        let manifest = sample();
        assert_eq!(check_platform(&manifest, "macos-arm64"), Ok(()));
        assert_eq!(
            check_platform(&manifest, "windows-x64"),
            Err(Refusal::Platform("macos-arm64".into()))
        );
        assert_eq!(check_interface(&manifest, 1), Ok(()));
        assert_eq!(
            check_interface(&manifest, 0),
            Err(Refusal::Interface {
                manifest: 1,
                host: 0
            })
        );
        assert!(check_interface(&manifest, 2).is_err());
    }

    #[test]
    fn a_listed_commit_is_bad() {
        let manifest = sample();
        assert!(bad_listed(
            &manifest,
            "e39677b58c1d2e3f4a5b6c7d8e9f0a1b2c3d4e5f"
        ));
        assert!(!bad_listed(&manifest, &manifest.sha));
    }
}
