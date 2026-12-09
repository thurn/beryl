use std::fs;
use std::io::Cursor;

use sha2::{Digest, Sha256};

use super::zip::ZipEntry;
use super::{
    TRAILER_MAGIC, Trailer, commit_staging, extract_archive, is_in_install_dir, parse_trailer,
};
use crate::support::Scratch;

/// Builds a minimal valid PE32+ image, appends `payload` and an optional Authenticode
/// certificate table, and sets `IMAGE_DIRECTORY_ENTRY_SECURITY` when `cert_table` is `Some`.
fn build_pe_image(
    archive: Option<&[u8]>,
    pre_archive_pad: usize,
    post_trailer_pad: usize,
    cert_table: Option<&[u8]>,
) -> (Vec<u8>, Option<Trailer>) {
    // DOS header (64 bytes) with e_lfanew = 0x80.
    let pe_offset: usize = 0x80;
    let optional_size: usize = 240; // Standard PE32+ optional header with 16 data directories.
    let header_end = pe_offset + 4 + 20 + optional_size;
    let mut image = vec![0u8; header_end.max(512)];
    image[0..2].copy_from_slice(b"MZ");
    image[0x3C..0x40].copy_from_slice(&(pe_offset as u32).to_le_bytes());

    // PE signature + COFF header.
    image[pe_offset..pe_offset + 4].copy_from_slice(b"PE\0\0");
    image[pe_offset + 4 + 16..pe_offset + 4 + 18]
        .copy_from_slice(&(optional_size as u16).to_le_bytes());

    // Optional header (PE32+).
    let opt = pe_offset + 24;
    image[opt..opt + 2].copy_from_slice(&0x020bu16.to_le_bytes());
    image[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());

    let trailer = if let Some(zip) = archive {
        image.resize(image.len() + pre_archive_pad, 0);
        let offset = image.len() as u64;
        let len = zip.len() as u64;
        image.extend_from_slice(zip);
        image.extend_from_slice(TRAILER_MAGIC);
        image.extend_from_slice(&offset.to_le_bytes());
        image.extend_from_slice(&len.to_le_bytes());
        image.resize(image.len() + post_trailer_pad, 0);
        Some(Trailer { offset, len })
    } else {
        None
    };

    if let Some(cert) = cert_table {
        let cert_offset = image.len() as u32;
        let cert_size = cert.len() as u32;
        let sec_entry = opt + 112 + 4 * 8;
        image[sec_entry..sec_entry + 4].copy_from_slice(&cert_offset.to_le_bytes());
        image[sec_entry + 4..sec_entry + 8].copy_from_slice(&cert_size.to_le_bytes());
        image.extend_from_slice(cert);
    }

    (image, trailer)
}

/// Builds a minimal stored-only ZIP32 archive in memory.
fn build_stored_zip(entries: &[(&str, &[u8], u16)], comment: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for &(name, data, method) in entries {
        let name_bytes = name.as_bytes();
        let local_offset = out.len() as u32;
        let size = data.len() as u32;

        // Local file header (30 bytes + name).
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unused by stored reader)
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header (46 bytes + name).
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&0u32.to_le_bytes()); // crc32
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);

    let comment_bytes = comment.as_bytes();
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&(comment_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(comment_bytes);
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn valid_archive_bytes() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let host_bytes = b"MZ-fake-signed-vellum-host-executable".to_vec();
    let dll_bytes = b"fake-vellum-game-dll-payload".to_vec();
    let asset_bytes = b"nested-asset-content-1234567890".to_vec();
    let sig_bytes = b"untrusted comment: test\nsig\ntrusted comment: test\nglobal\n".to_vec();

    let manifest_json = format!(
        r#"{{
  "format": 1,
  "serial": 7,
  "sha": "5cfc8c2573a1d0e4b6f2c9e8a7d6b5c4f3e2d1c0",
  "built_at": "2026-12-02T10:00:00Z",
  "platform": "windows-x64",
  "interface": [1, 0],
  "save_format": 16,
  "files": [
    {{
      "path": "vellum_game.dll",
      "sha256": "{}",
      "size": {},
      "group": "base"
    }},
    {{
      "path": "assets/data.bin",
      "sha256": "{}",
      "size": {},
      "group": "base"
    }}
  ],
  "bad": []
}}"#,
        sha256_hex(&dll_bytes),
        dll_bytes.len(),
        sha256_hex(&asset_bytes),
        asset_bytes.len(),
    );
    let comment = format!(r#"{{"host_sha256":"{}"}}"#, sha256_hex(&host_bytes));
    let zip = build_stored_zip(
        &[
            ("Vellum.exe", &host_bytes, 0),
            ("seed/manifest.json", manifest_json.as_bytes(), 0),
            ("seed/manifest.sig", &sig_bytes, 0),
            ("seed/vellum_game.dll", &dll_bytes, 0),
            ("seed/assets/data.bin", &asset_bytes, 0),
        ],
        &comment,
    );
    (zip, host_bytes, dll_bytes, asset_bytes)
}

#[test]
fn parse_trailer_unsigned() {
    let (zip, ..) = valid_archive_bytes();
    let (image, expected) = build_pe_image(Some(&zip), 6, 0, None);
    let mut cursor = Cursor::new(image);
    assert_eq!(parse_trailer(&mut cursor).unwrap(), expected);
}

#[test]
fn parse_trailer_with_certificate_table_and_alignment_padding() {
    let (zip, ..) = valid_archive_bytes();
    let fake_cert = vec![0x30u8; 128];
    for pad in [0usize, 1, 3, 7] {
        let (image, expected) = build_pe_image(Some(&zip), 2, pad, Some(&fake_cert));
        let mut cursor = Cursor::new(image);
        assert_eq!(
            parse_trailer(&mut cursor).unwrap(),
            expected,
            "failed for post-trailer padding {pad}"
        );
    }
}

#[test]
fn parse_trailer_returns_none_without_archive() {
    let (unsigned, _) = build_pe_image(None, 0, 0, None);
    assert_eq!(parse_trailer(&mut Cursor::new(unsigned)).unwrap(), None);

    let fake_cert = vec![0x30u8; 64];
    let (signed, _) = build_pe_image(None, 0, 0, Some(&fake_cert));
    assert_eq!(parse_trailer(&mut Cursor::new(signed)).unwrap(), None);
}

#[test]
fn extract_archive_verifies_and_writes_files() {
    let (zip, host_bytes, dll_bytes, asset_bytes) = valid_archive_bytes();
    let (image, trailer) = build_pe_image(Some(&zip), 4, 2, Some(&[0x30u8; 96]));
    let trailer = trailer.expect("trailer");
    let scratch = Scratch::new("selfinstall-extract");
    let target = scratch.path().join("Vellum");

    let extracted = extract_archive(&mut Cursor::new(image), trailer, &target).unwrap();
    assert_eq!(extracted.host_exe, target.join("Vellum.exe"));
    assert_eq!(extracted.display_version, "2026.12.02");
    assert_eq!(fs::read(target.join("Vellum.exe")).unwrap(), host_bytes);
    assert_eq!(
        fs::read(target.join("seed").join("vellum_game.dll")).unwrap(),
        dll_bytes
    );
    assert_eq!(
        fs::read(target.join("seed").join("assets").join("data.bin")).unwrap(),
        asset_bytes
    );
    assert!(target.join("seed").join("manifest.json").is_file());
    assert!(target.join("seed").join("manifest.sig").is_file());
}

#[test]
fn extract_archive_refuses_wrong_seed_hash() {
    let host_bytes = b"MZ-host".to_vec();
    let dll_bytes = b"actual-dll-bytes".to_vec();
    let wrong_hash = "0".repeat(64);
    let manifest_json = format!(
        r#"{{
  "format": 1,
  "serial": 1,
  "sha": "5cfc8c2573a1d0e4b6f2c9e8a7d6b5c4f3e2d1c0",
  "built_at": "2026-12-02T10:00:00Z",
  "platform": "windows-x64",
  "interface": [1, 0],
  "save_format": 16,
  "files": [
    {{"path": "vellum_game.dll", "sha256": "{wrong_hash}", "size": {}, "group": "base"}}
  ],
  "bad": []
}}"#,
        dll_bytes.len()
    );
    let comment = format!(r#"{{"host_sha256":"{}"}}"#, sha256_hex(&host_bytes));
    let zip = build_stored_zip(
        &[
            ("Vellum.exe", &host_bytes, 0),
            ("seed/manifest.json", manifest_json.as_bytes(), 0),
            ("seed/vellum_game.dll", &dll_bytes, 0),
        ],
        &comment,
    );
    let (image, trailer) = build_pe_image(Some(&zip), 0, 0, None);
    let scratch = Scratch::new("selfinstall-bad-seed-hash");
    let target = scratch.path().join("Vellum");

    let error = extract_archive(&mut Cursor::new(image), trailer.unwrap(), &target).unwrap_err();
    assert!(
        error.contains("SHA-256 mismatch"),
        "unexpected error: {error}"
    );
    assert!(!target.join("Vellum.exe").exists());
    assert!(!target.join("seed").exists());
}

#[test]
fn extract_archive_refuses_wrong_host_hash() {
    let (zip, ..) = valid_archive_bytes();
    let bad_comment = format!(r#"{{"host_sha256":"{}"}}"#, "f".repeat(64));
    // Rebuild with wrong host_sha256.
    let _ = zip;
    let host_bytes = b"MZ-host".to_vec();
    let dll_bytes = b"dll".to_vec();
    let manifest_json = format!(
        r#"{{
  "format": 1,
  "serial": 1,
  "sha": "5cfc8c2573a1d0e4b6f2c9e8a7d6b5c4f3e2d1c0",
  "built_at": "2026-12-02T10:00:00Z",
  "platform": "windows-x64",
  "interface": [1, 0],
  "save_format": 16,
  "files": [
    {{"path": "vellum_game.dll", "sha256": "{}", "size": {}, "group": "base"}}
  ],
  "bad": []
}}"#,
        sha256_hex(&dll_bytes),
        dll_bytes.len()
    );
    let bad_zip = build_stored_zip(
        &[
            ("Vellum.exe", &host_bytes, 0),
            ("seed/manifest.json", manifest_json.as_bytes(), 0),
            ("seed/vellum_game.dll", &dll_bytes, 0),
        ],
        &bad_comment,
    );
    let (image, trailer) = build_pe_image(Some(&bad_zip), 0, 0, None);
    let scratch = Scratch::new("selfinstall-bad-host-hash");
    let target = scratch.path().join("Vellum");

    let error = extract_archive(&mut Cursor::new(image), trailer.unwrap(), &target).unwrap_err();
    assert!(
        error.contains("Vellum.exe SHA-256 mismatch"),
        "unexpected error: {error}"
    );
    assert!(!target.join("Vellum.exe").exists());
}

#[test]
fn extract_archive_refuses_path_traversal_and_unsafe_names() {
    let host_bytes = b"MZ-host".to_vec();
    let comment = format!(r#"{{"host_sha256":"{}"}}"#, sha256_hex(&host_bytes));
    let manifest_json = br#"{"format":1,"serial":1,"sha":"5cfc8c2573a1d0e4b6f2c9e8a7d6b5c4f3e2d1c0","built_at":"2026-12-02T10:00:00Z","platform":"windows-x64","interface":[1,0],"save_format":16,"files":[],"bad":[]}"#;

    for bad_name in [
        "seed/../evil.dll",
        "../evil.exe",
        "/absolute.exe",
        "C:evil.exe",
        "seed/C:evil.dll",
        "seed\\evil.dll",
        "other.exe",
    ] {
        let zip = build_stored_zip(
            &[
                ("Vellum.exe", &host_bytes, 0),
                ("seed/manifest.json", manifest_json, 0),
                (bad_name, b"bad", 0),
            ],
            &comment,
        );
        let (image, trailer) = build_pe_image(Some(&zip), 0, 0, None);
        let scratch = Scratch::new("selfinstall-unsafe-name");
        let target = scratch.path().join("Vellum");

        let error =
            extract_archive(&mut Cursor::new(image), trailer.unwrap(), &target).unwrap_err();
        assert!(
            error.contains("not a safe path")
                || error.contains("must be Vellum.exe or under seed/"),
            "unexpected error for {bad_name:?}: {error}"
        );
        assert!(!target.exists(), "target was created for {bad_name:?}");
    }
}

/// A seed path that the updater would refuse is refused before anything is written: on Windows,
/// `NUL` opens a device and `a.dll` and `A.DLL` are one file.
#[test]
fn extract_archive_refuses_seed_paths_the_updater_refuses() {
    let host_bytes = b"MZ-host".to_vec();
    let body = b"bytes".to_vec();
    let comment = format!(r#"{{"host_sha256":"{}"}}"#, sha256_hex(&host_bytes));
    for paths in [&["NUL"][..], &["data."][..], &["a.dll", "A.DLL"][..]] {
        let files: Vec<String> = paths
            .iter()
            .map(|path| {
                format!(
                    r#"{{"path":"{path}","sha256":"{}","size":{},"group":"base"}}"#,
                    sha256_hex(&body),
                    body.len()
                )
            })
            .collect();
        let manifest_json = format!(
            r#"{{"format":1,"serial":1,"sha":"5cfc8c2573a1d0e4b6f2c9e8a7d6b5c4f3e2d1c0","built_at":"2026-12-02T10:00:00Z","platform":"windows-x64","interface":[1,0],"save_format":16,"files":[{}],"bad":[]}}"#,
            files.join(",")
        );
        let names: Vec<String> = paths.iter().map(|path| format!("seed/{path}")).collect();
        let mut entries: Vec<(&str, &[u8], u16)> = vec![
            ("Vellum.exe", &host_bytes, 0),
            ("seed/manifest.json", manifest_json.as_bytes(), 0),
        ];
        entries.extend(names.iter().map(|name| (name.as_str(), &body[..], 0)));
        let zip = build_stored_zip(&entries, &comment);
        let (image, trailer) = build_pe_image(Some(&zip), 0, 0, None);
        let scratch = Scratch::new("selfinstall-refused-seed-path");
        let target = scratch.path().join("Vellum");

        let error =
            extract_archive(&mut Cursor::new(image), trailer.unwrap(), &target).unwrap_err();
        assert!(
            error.contains("seed/manifest.json is invalid"),
            "unexpected error for {paths:?}: {error}"
        );
        assert!(!target.exists(), "target was created for {paths:?}");
    }
}

#[test]
fn extract_archive_refuses_compressed_entries() {
    let host_bytes = b"MZ-host".to_vec();
    let comment = format!(r#"{{"host_sha256":"{}"}}"#, sha256_hex(&host_bytes));
    let zip = build_stored_zip(&[("Vellum.exe", &host_bytes, 8)], &comment);
    let (image, trailer) = build_pe_image(Some(&zip), 0, 0, None);
    let scratch = Scratch::new("selfinstall-compressed");
    let target = scratch.path().join("Vellum");

    let error = extract_archive(&mut Cursor::new(image), trailer.unwrap(), &target).unwrap_err();
    assert!(
        error.contains("unsupported compression method 8"),
        "unexpected error: {error}"
    );
}

#[test]
fn is_in_install_dir_distinguishes_installed_from_downloads() {
    let scratch = Scratch::new("selfinstall-in-dir");
    let install_dir = scratch.path().join("Programs").join("Vellum");
    let downloads = scratch.path().join("Downloads");
    fs::create_dir_all(&install_dir).unwrap();
    fs::create_dir_all(&downloads).unwrap();
    let installed_exe = install_dir.join("Vellum.exe");
    let setup_exe = downloads.join("VellumSetup.exe");
    fs::write(&installed_exe, b"").unwrap();
    fs::write(&setup_exe, b"").unwrap();

    assert!(is_in_install_dir(&installed_exe, &install_dir));
    assert!(!is_in_install_dir(&setup_exe, &install_dir));
    assert!(!is_in_install_dir(
        &setup_exe,
        &scratch.path().join("Missing")
    ));
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "verifies HKCU uninstall registry values via RegOpenKeyExW/RegQueryValueExW and sets test env overrides"
)]
mod windows_tests {
    use std::ffi::OsStr;
    use std::ptr;
    use std::sync::Mutex;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };

    use super::*;
    use crate::selfinstall::win;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct EnvVarGuard {
        name: &'static str,
        previous: Option<std::ffi::OsString>,
    }

    impl EnvVarGuard {
        fn set(name: &'static str, value: impl AsRef<OsStr>) -> EnvVarGuard {
            let previous = std::env::var_os(name);
            // SAFETY: serialized by `ENV_LOCK` within this test module.
            unsafe {
                std::env::set_var(name, value);
            }
            EnvVarGuard { name, previous }
        }
    }

    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            // SAFETY: serialized by `ENV_LOCK` within this test module.
            unsafe {
                if let Some(prev) = &self.previous {
                    std::env::set_var(self.name, prev);
                } else {
                    std::env::remove_var(self.name);
                }
            }
        }
    }

    fn read_reg_sz(subkey: &str, name: &str) -> Result<Option<String>, u32> {
        let subkey_w = win::wide_null(subkey);
        let mut hkey: HKEY = ptr::null_mut();
        // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `hkey` is a valid out-pointer.
        let open = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_READ,
                &raw mut hkey,
            )
        };
        if open == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if open != ERROR_SUCCESS {
            return Err(open);
        }
        let name_w = win::wide_null(name);
        let mut value_type = 0u32;
        let mut byte_len = 0u32;
        // SAFETY: queries the required buffer size in bytes.
        let first = unsafe {
            RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                ptr::null(),
                &raw mut value_type,
                ptr::null_mut(),
                &raw mut byte_len,
            )
        };
        if first != ERROR_SUCCESS {
            unsafe { RegCloseKey(hkey) };
            return Err(first);
        }
        assert_eq!(value_type, REG_SZ);
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        // SAFETY: `buf` has at least `byte_len` bytes.
        let second = unsafe {
            RegQueryValueExW(
                hkey,
                name_w.as_ptr(),
                ptr::null(),
                &raw mut value_type,
                buf.as_mut_ptr().cast::<u8>(),
                &raw mut byte_len,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if second != ERROR_SUCCESS {
            return Err(second);
        }
        let words = (byte_len as usize) / 2;
        let slice = &buf[..words];
        let trimmed = slice.strip_suffix(&[0]).unwrap_or(slice);
        Ok(Some(String::from_utf16_lossy(trimmed)))
    }

    #[test]
    fn windows_install_and_uninstall_round_trip() {
        let _lock = ENV_LOCK.lock().unwrap();
        let scratch = Scratch::new("selfinstall-win");
        let install_dir = scratch.path().join("Programs").join("Vellum");
        let start_menu = scratch.path().join("StartMenu");
        let player_data = scratch.path().join("com.playvellum");
        fs::create_dir_all(&player_data).unwrap();
        let sentinel = player_data.join("settings.json");
        fs::write(&sentinel, b"{\"keep\":true}").unwrap();

        let subkey = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\VellumTest-{}",
            std::process::id()
        );
        let _g1 = EnvVarGuard::set("VELLUM_TEST_INSTALL_DIR", &install_dir);
        let _g2 = EnvVarGuard::set("VELLUM_TEST_START_MENU_DIR", &start_menu);
        let _g3 = EnvVarGuard::set("VELLUM_TEST_UNINSTALL_KEY", &subkey);

        let paths = win::install_paths().unwrap();
        assert_eq!(paths.install_dir, install_dir);
        assert_eq!(paths.shortcut, start_menu.join("Vellum.lnk"));
        assert_eq!(paths.uninstall_subkey, subkey);

        let (zip, host_bytes, dll_bytes, asset_bytes) = valid_archive_bytes();
        let (image, _) = build_pe_image(Some(&zip), 4, 3, Some(&[0x30u8; 64]));
        let mut cursor = Cursor::new(image);
        let trailer = parse_trailer(&mut cursor).unwrap().expect("trailer");

        let installed_exe = win::install_from_reader(&mut cursor, trailer, &paths).unwrap();
        assert_eq!(installed_exe, install_dir.join("Vellum.exe"));
        assert_eq!(fs::read(&installed_exe).unwrap(), host_bytes);
        assert_eq!(
            fs::read(install_dir.join("seed").join("vellum_game.dll")).unwrap(),
            dll_bytes
        );
        assert_eq!(
            fs::read(install_dir.join("seed").join("assets").join("data.bin")).unwrap(),
            asset_bytes
        );

        let lnk_bytes = fs::read(&paths.shortcut).expect("Vellum.lnk should exist");
        assert!(lnk_bytes.len() >= 76, "shortcut too short");
        assert_eq!(
            u32::from_le_bytes(lnk_bytes[0..4].try_into().unwrap()),
            0x0000_004c,
            "Vellum.lnk missing Shell Link Header magic"
        );

        assert_eq!(
            read_reg_sz(&subkey, "DisplayName").unwrap().as_deref(),
            Some("Vellum")
        );
        assert_eq!(
            read_reg_sz(&subkey, "DisplayVersion").unwrap().as_deref(),
            Some("2026.12.02")
        );
        assert_eq!(
            read_reg_sz(&subkey, "InstallLocation").unwrap().as_deref(),
            Some(install_dir.display().to_string().as_str())
        );
        let expected_uninstall = format!("\"{}\" --uninstall", installed_exe.display());
        assert_eq!(
            read_reg_sz(&subkey, "UninstallString").unwrap().as_deref(),
            Some(expected_uninstall.as_str())
        );

        // Now run --uninstall and verify install folder, shortcut, and registry key are removed,
        // while the player's data folder stays untouched.
        win::uninstall(&paths, None).unwrap();
        assert!(!install_dir.exists(), "install folder should be removed");
        assert!(!paths.shortcut.exists(), "Vellum.lnk should be removed");
        assert_eq!(
            read_reg_sz(&subkey, "DisplayName").unwrap(),
            None,
            "uninstall registry key should be removed"
        );
        assert_eq!(
            fs::read(&sentinel).unwrap(),
            b"{\"keep\":true}",
            "player data folder must be preserved"
        );
    }
}

#[test]
fn failed_commit_leaves_the_old_install_intact() {
    let scratch = Scratch::new("selfinstall-commit-rollback");
    let target = scratch.path().join("Vellum");
    let staging = scratch.path().join("staging");
    fs::create_dir_all(target.join("seed")).unwrap();
    fs::create_dir_all(staging.join("seed")).unwrap();
    fs::write(target.join("Vellum.exe"), b"old-host").unwrap();
    fs::write(target.join("seed").join("a.bin"), b"old-a").unwrap();
    // The first entry moves in; the second has no staged file, so its rename fails.
    fs::write(staging.join("Vellum.exe"), b"new-host").unwrap();
    let entry = |name: &str| ZipEntry {
        name: name.to_string(),
        local_header_offset: 0,
        size: 0,
    };
    let entries = [entry("Vellum.exe"), entry("seed/a.bin")];

    assert!(commit_staging(&staging, &target, &entries).is_err());

    assert_eq!(fs::read(target.join("Vellum.exe")).unwrap(), b"old-host");
    assert_eq!(
        fs::read(target.join("seed").join("a.bin")).unwrap(),
        b"old-a"
    );
    let mut names: Vec<_> = fs::read_dir(&target)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["Vellum.exe", "seed"]);
}
