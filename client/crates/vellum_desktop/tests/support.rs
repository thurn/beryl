//! Shared helpers for `vellum_desktop` integration and host tests: paths to the compiled C stub
//! libraries, a test minisign signer, and helpers that install signed or unsigned versions into
//! an update folder.
#![allow(
    dead_code,
    reason = "Cargo compiles tests/*.rs as a standalone test target where these helpers have no caller"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use vellum_update::key::ALGORITHM;
use vellum_update::{Keys, Layout, PublicKey};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The library's file name inside a version folder.
#[cfg(target_os = "macos")]
pub const LIBRARY: &str = "libvellum_game.dylib";
#[cfg(target_os = "linux")]
pub const LIBRARY: &str = "libvellum_game.so";
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub const LIBRARY: &str = "vellum_game.dll";

/// The platform string used in test manifests on this host.
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos-arm64"
} else if cfg!(target_os = "linux") {
    "linux-x64"
} else {
    "windows-x64"
};

/// A temporary folder under `std::env::temp_dir()`, removed when dropped.
pub struct Scratch(PathBuf);

impl Scratch {
    /// Creates a fresh empty folder whose name includes `name`, the process ID and a counter.
    pub fn new(name: &str) -> Scratch {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("vellum-desktop-{name}-{}-{id}", std::process::id()));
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

/// A deterministic Ed25519 minisign signer for host tests.
pub struct TestSigner {
    id: [u8; 8],
    key: SigningKey,
}

impl TestSigner {
    /// Creates a test signer from `seed`.
    pub fn new(seed: u8) -> TestSigner {
        TestSigner {
            id: [seed; 8],
            key: SigningKey::from_bytes(&[seed; 32]),
        }
    }

    /// The [`Keys`] that trust this signer.
    pub fn keys(&self) -> Keys {
        let mut bytes = ALGORITHM.to_vec();
        bytes.extend(self.id);
        bytes.extend(self.key.verifying_key().to_bytes());
        let text = format!(
            "untrusted comment: vellum desktop test key\n{}\n",
            encode_base64(&bytes)
        );
        Keys::one(PublicKey::parse(&text).expect("valid test public key"))
    }

    /// Signs `message` with the legacy minisign `Ed` layout.
    pub fn sign(&self, message: &[u8]) -> Vec<u8> {
        const COMMENT: &str = "timestamp:1764669600\tfile:manifest.json";
        let signature = self.key.sign(message).to_bytes();
        let mut blob = ALGORITHM.to_vec();
        blob.extend(self.id);
        blob.extend(signature);
        let mut covered = signature.to_vec();
        covered.extend_from_slice(COMMENT.as_bytes());
        let global = self.key.sign(&covered).to_bytes();
        format!(
            "untrusted comment: signature from vellum desktop test key\n{}\ntrusted comment: {COMMENT}\n{}\n",
            encode_base64(&blob),
            encode_base64(&global)
        )
        .into_bytes()
    }
}

/// The stub library that exports the full C interface and does nothing.
pub fn stub_ok() -> &'static Path {
    Path::new(env!("VELLUM_STUB_OK"))
}

/// The commit [`stub_ok`] and the other stubs report from `vellum_build_info`.
pub const STUB_COMMIT: &str = "0000000000000000000000000000000000000000";

/// The stub library like [`stub_ok`] that reports [`OTHER_BUILD_COMMIT`] instead.
pub fn stub_other_build() -> &'static Path {
    Path::new(env!("VELLUM_STUB_OTHER_BUILD"))
}

/// The stub library like [`stub_ok`] that also exports `vellum_client_key_code` and counts the
/// keys it is sent (`vellum_stub_key_calls`, `vellum_stub_key_code_calls`,
/// `vellum_stub_last_usage`).
pub fn stub_key_code() -> &'static Path {
    Path::new(env!("VELLUM_STUB_KEY_CODE"))
}

/// The commit [`stub_other_build`] reports from `vellum_build_info`.
pub const OTHER_BUILD_COMMIT: &str = "2222222222222222222222222222222222222222";

/// The stub library that reports a different `vellum_interface_version` major.
pub fn stub_bad_major() -> &'static Path {
    Path::new(env!("VELLUM_STUB_BAD_MAJOR"))
}

/// The stub library whose `vellum_client_new` returns `NULL`.
pub fn stub_null_start() -> &'static Path {
    Path::new(env!("VELLUM_STUB_NULL_START"))
}

/// The stub library whose `vellum_client_new` returns `NULL` and whose start error is the
/// library's, for a seed folder without a card store.
pub fn stub_missing_card_store() -> &'static Path {
    Path::new(env!("VELLUM_STUB_MISSING_CARD_STORE"))
}

/// The stub library that aborts inside `vellum_client_frame`.
pub fn stub_abort_frame() -> &'static Path {
    Path::new(env!("VELLUM_STUB_ABORT_FRAME"))
}

/// Parameters for [`install_signed_version`].
pub struct SignedSpec<'a> {
    pub dir_sha: &'a str,
    pub manifest_sha: &'a str,
    pub serial: u64,
    pub interface_major: u32,
    pub platform: &'a str,
    pub library: &'a Path,
    pub extra_base: &'a [(&'a str, &'a [u8])],
}

/// Copies `spec.library` and `spec.extra_base` files into `update/versions/<dir_sha>/` under
/// `data_dir`, writes a manifest listing every base file (including `LIBRARY`), and signs it
/// with `signer`.
pub fn install_signed_version(
    data_dir: &Path,
    spec: &SignedSpec<'_>,
    signer: &TestSigner,
) -> PathBuf {
    let layout = Layout::new(data_dir);
    let dir = layout.version(spec.dir_sha);
    std::fs::create_dir_all(&dir).expect("create version directory");
    let lib_dest = dir.join(LIBRARY);
    std::fs::copy(spec.library, &lib_dest).expect("copy library into version directory");
    let lib_bytes = std::fs::read(&lib_dest).expect("read copied library");

    let mut files = vec![file_json(LIBRARY, &lib_bytes, "base")];
    for &(rel, bytes) in spec.extra_base {
        let dest = dir.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).expect("create asset parent");
        }
        std::fs::write(&dest, bytes).expect("write base asset");
        files.push(file_json(rel, bytes, "base"));
    }

    let manifest = format!(
        "{{\n  \"format\": 1,\n  \"serial\": {},\n  \"sha\": \"{}\",\n  \
         \"built_at\": \"2026-12-01T00:00:00Z\",\n  \"platform\": \"{}\",\n  \
         \"interface\": [{}, 1],\n  \"save_format\": 1,\n  \
         \"files\": [\n    {}\n  ]\n}}\n",
        spec.serial,
        spec.manifest_sha,
        spec.platform,
        spec.interface_major,
        files.join(",\n    ")
    );
    let manifest_bytes = manifest.as_bytes();
    std::fs::write(layout.signature(spec.dir_sha), signer.sign(manifest_bytes))
        .expect("write signature");
    std::fs::write(layout.manifest(spec.dir_sha), manifest_bytes).expect("write signed manifest");
    dir
}

/// Formats one manifest `files` entry as JSON.
fn file_json(path: &str, bytes: &[u8], group: &str) -> String {
    format!(
        "{{\"path\": \"{path}\", \"sha256\": \"{}\", \"size\": {}, \"group\": \"{group}\"}}",
        sha256_hex(bytes),
        bytes.len()
    )
}

/// Lowercase hex SHA-256 of `bytes`.
fn sha256_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut text = String::with_capacity(64);
    for byte in digest {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0xf)]));
    }
    text
}

/// Standard base64 encoding with padding.
fn encode_base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let mut group = [0u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes([0, group[0], group[1], group[2]]);
        for digit in 0..4 {
            if digit <= chunk.len() {
                text.push(char::from(
                    DIGITS[(value >> (18 - 6 * digit) & 63) as usize],
                ));
            } else {
                text.push('=');
            }
        }
    }
    text
}
