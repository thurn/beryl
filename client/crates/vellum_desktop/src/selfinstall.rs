//! Windows self-installer and uninstaller for `VellumSetup.exe`.
//!
//! A shipped Windows installer is the `vellum_desktop` PE executable with a stored-only ZIP
//! archive and a 26-byte trailer appended, then Authenticode-signed once as a whole:
//!
//! ```text
//! +-------------------------------------------------------------------+
//! | Host PE image (`vellum_desktop`)                                   |
//! +-------------------------------------------------------------------+
//! | Zero padding (packer aligns trailer end to an 8-byte boundary)    |
//! +-------------------------------------------------------------------+
//! | Stored-only ZIP32 archive (`Vellum.exe`, `seed/...`)               |
//! +-------------------------------------------------------------------+
//! | 26-byte trailer:                                                  |
//! |   [0..10]  magic `VELLUMSEED`                                     |
//! |   [10..18] archive file offset (little-endian u64)                |
//! |   [18..26] archive byte length (little-endian u64)                |
//! +-------------------------------------------------------------------+
//! | Optional 0..=7 zero alignment bytes inserted by a signer          |
//! +-------------------------------------------------------------------+
//! | Optional Authenticode certificate table                           |
//! |   (file offset in `IMAGE_DIRECTORY_ENTRY_SECURITY`, index 4)      |
//! +-------------------------------------------------------------------+
//! ```
//!
//! ## Archive contract for the Python packer
//!
//! - The archive must be a standard ZIP32 file whose entries all use compression method `0`
//!   (stored, uncompressed).
//! - The ZIP archive comment must be UTF-8 JSON containing `"host_sha256"`, the lowercase hex
//!   SHA-256 of the archived `Vellum.exe` (which the packer signed independently before packing).
//! - Required entries:
//!   - `Vellum.exe`: the separately signed installed host executable.
//!   - `seed/manifest.json`: the published version manifest (`vellum_update::Manifest`).
//!   - `seed/<path>` for every file in `seed/manifest.json` whose `group` is `"base"`.
//! - Optional entries:
//!   - `seed/manifest.sig`: the detached minisign signature of `seed/manifest.json`.
//!   - `seed/<path>` for any non-`base` file listed in `seed/manifest.json`.
//! - Entry names use `/` separators, never contain `..`, `.`, backslashes, drive letters, NUL
//!   bytes, or leading `/`, and must not name anything outside `Vellum.exe` and `seed/`.
//!
//! When `VellumSetup.exe` runs outside `%LOCALAPPDATA%\Programs\Vellum`, it extracts and verifies
//! the archive there, writes the per-user Start-menu shortcut `Vellum.lnk` and uninstall entry
//! under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Vellum`, starts the installed
//! `Vellum.exe`, and exits. Running with no trailer or from inside the install folder continues
//! straight into the game. Running with `--uninstall` removes the install folder, shortcut, and
//! registry entry while leaving the player's data folder intact.

#[cfg(windows)]
#[path = "selfinstall_win.rs"]
pub(crate) mod win;
#[path = "selfinstall_zip.rs"]
mod zip;

use std::collections::{HashMap, HashSet};
use std::fs;
#[cfg(windows)]
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use vellum_update::manifest;

use self::zip::{ZipEntry, extract_entry, read_entry_bytes, read_stored_zip};

/// The 10-byte magic that starts the 26-byte self-installer trailer.
pub const TRAILER_MAGIC: &[u8; 10] = b"VELLUMSEED";

/// The trailer's fixed size in bytes: 10-byte magic + two little-endian `u64` fields.
pub const TRAILER_LEN: u64 = 26;

/// Maximum zero padding bytes tolerated between the trailer and the region end (Authenticode
/// pads certificate tables to 8-byte alignment).
const MAX_ALIGNMENT_PADDING: usize = 7;

/// Largest `seed/manifest.json` accepted from an archive.
const MAX_MANIFEST_BYTES: u64 = 1 << 20;

/// PE optional header magic for 32-bit images (PE32).
const PE32_MAGIC: u16 = 0x010b;

/// PE optional header magic for 64-bit images (PE32+).
const PE32_PLUS_MAGIC: u16 = 0x020b;

/// Index of `IMAGE_DIRECTORY_ENTRY_SECURITY` in the PE optional header's data directory array.
const SECURITY_DIRECTORY_INDEX: u32 = 4;

/// Location of the stored-only ZIP archive inside the installer executable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trailer {
    /// File offset where the ZIP archive begins.
    pub offset: u64,
    /// Byte length of the ZIP archive.
    pub len: u64,
}

/// Summary of a verified archive extraction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extracted {
    /// Path to the extracted `Vellum.exe` in the target folder.
    pub host_exe: PathBuf,
    /// Display version derived from `seed/manifest.json` for the uninstall entry.
    pub display_version: String,
}

/// Whether `main` should continue launching the game or exit after self-install / uninstall.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Exit,
}

/// Runs Windows self-install or `--uninstall` before any window opens.
#[cfg(windows)]
pub fn maybe_run() -> Result<Outcome, String> {
    let paths = win::install_paths()?;
    let current_exe =
        std::env::current_exe().map_err(|error| format!("current executable unknown: {error}"))?;
    if std::env::args_os().skip(1).any(|arg| arg == "--uninstall") {
        win::uninstall(&paths, Some(&current_exe))?;
        return Ok(Outcome::Exit);
    }

    let mut file = File::open(&current_exe).map_err(|error| {
        format!(
            "could not open {} to check for installer archive: {error}",
            current_exe.display()
        )
    })?;
    let Some(trailer) = parse_trailer(&mut file)? else {
        return Ok(Outcome::Continue);
    };
    if is_in_install_dir(&current_exe, &paths.install_dir) {
        return Ok(Outcome::Continue);
    }

    let installed_exe = win::install_from_reader(&mut file, trailer, &paths)?;
    let mut command = std::process::Command::new(&installed_exe);
    command.current_dir(&paths.install_dir);
    start_installed(&mut command, &installed_exe)?;
    Ok(Outcome::Exit)
}

/// Starts the installed host and leaves it running, as the installer does for a player.
#[cfg(all(windows, not(feature = "test-hooks")))]
fn start_installed(command: &mut std::process::Command, exe: &Path) -> Result<(), String> {
    command
        .spawn()
        .map(drop)
        .map_err(|error| format!("could not start installed host {}: {error}", exe.display()))
}

/// A `test-hooks` build gives the installed host the installer's own flags and waits for it,
/// so that a check sees the installed host's output and exit status through the installer's.
#[cfg(all(windows, feature = "test-hooks"))]
fn start_installed(command: &mut std::process::Command, exe: &Path) -> Result<(), String> {
    let status = command
        .args(std::env::args_os().skip(1))
        .status()
        .map_err(|error| format!("could not start installed host {}: {error}", exe.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the installed host {} exited with {status}",
            exe.display()
        ))
    }
}

/// Reads the PE header and searches for the 26-byte `VELLUMSEED` trailer before the Authenticode
/// certificate table (if present) or end of file.
///
/// Returns `Ok(None)` for a valid PE file that carries no trailer.
pub fn parse_trailer<R: Read + Seek>(reader: &mut R) -> Result<Option<Trailer>, String> {
    let file_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|error| format!("could not seek executable: {error}"))?;
    let region_end = pe_signed_region_end(reader, file_len)?;
    if region_end < TRAILER_LEN {
        return Ok(None);
    }

    let tail_len = usize::try_from(region_end.min(TRAILER_LEN + MAX_ALIGNMENT_PADDING as u64))
        .unwrap_or(TRAILER_LEN as usize + MAX_ALIGNMENT_PADDING);
    let tail_start = region_end - tail_len as u64;
    reader
        .seek(SeekFrom::Start(tail_start))
        .map_err(|error| format!("could not seek to trailer region: {error}"))?;
    let mut tail = vec![0u8; tail_len];
    reader
        .read_exact(&mut tail)
        .map_err(|error| format!("could not read trailer region: {error}"))?;

    // Try 0..=7 zero alignment bytes after the trailer. Do not strip zeros blindly, because
    // the trailer ends with little-endian `archive_len`, whose high bytes are normally zero.
    for pad in 0..=MAX_ALIGNMENT_PADDING {
        let needed = TRAILER_LEN as usize + pad;
        if tail.len() < needed {
            break;
        }
        if !tail[tail.len() - pad..].iter().all(|&byte| byte == 0) {
            break;
        }
        let start = tail.len() - needed;
        let candidate = &tail[start..start + TRAILER_LEN as usize];
        if &candidate[0..10] != TRAILER_MAGIC {
            continue;
        }
        let offset = u64::from_le_bytes(candidate[10..18].try_into().expect("8-byte slice"));
        let len = u64::from_le_bytes(candidate[18..26].try_into().expect("8-byte slice"));
        let trailer_pos = region_end - needed as u64;
        let archive_end = offset
            .checked_add(len)
            .ok_or("trailer archive offset + length overflowed")?;
        if offset == 0 || len == 0 || archive_end > trailer_pos {
            return Err(format!(
                "trailer archive range {offset}..{archive_end} is out of bounds (trailer at {trailer_pos})"
            ));
        }
        return Ok(Some(Trailer { offset, len }));
    }
    Ok(None)
}

/// Returns the file offset where the Authenticode certificate table begins, or `file_len` when
/// the PE image has no security directory entry.
fn pe_signed_region_end<R: Read + Seek>(reader: &mut R, file_len: u64) -> Result<u64, String> {
    if file_len < 64 {
        return Err("file is too small to be a PE image".to_owned());
    }
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|error| format!("could not seek to DOS header: {error}"))?;
    let mut dos = [0u8; 64];
    reader
        .read_exact(&mut dos)
        .map_err(|error| format!("could not read DOS header: {error}"))?;
    if &dos[0..2] != b"MZ" {
        return Err("file does not start with a DOS MZ header".to_owned());
    }
    let pe_offset = u64::from(read_u32_le(&dos[0x3C..0x40]));
    if pe_offset.checked_add(24).is_none_or(|end| end > file_len) {
        return Err("PE header offset points past end of file".to_owned());
    }

    reader
        .seek(SeekFrom::Start(pe_offset))
        .map_err(|error| format!("could not seek to PE header: {error}"))?;
    let mut pe_coff = [0u8; 24];
    reader
        .read_exact(&mut pe_coff)
        .map_err(|error| format!("could not read PE header: {error}"))?;
    if &pe_coff[0..4] != b"PE\0\0" {
        return Err("PE signature is missing".to_owned());
    }
    let optional_size = usize::from(read_u16_le(&pe_coff[20..22]));
    let optional_offset = pe_offset + 24;
    if optional_size < 2
        || optional_offset
            .checked_add(optional_size as u64)
            .is_none_or(|end| end > file_len)
    {
        return Err("PE optional header is truncated".to_owned());
    }

    let mut optional = vec![0u8; optional_size];
    reader
        .read_exact(&mut optional)
        .map_err(|error| format!("could not read PE optional header: {error}"))?;
    let magic = read_u16_le(&optional[0..2]);
    let (count_offset, dir_offset) = match magic {
        PE32_MAGIC => (92usize, 96usize),
        PE32_PLUS_MAGIC => (108usize, 112usize),
        other => {
            return Err(format!(
                "unsupported PE optional header magic 0x{other:04x}"
            ));
        }
    };

    if optional.len() < count_offset + 4 {
        return Ok(file_len);
    }
    let directory_count = read_u32_le(&optional[count_offset..count_offset + 4]);
    let security_entry = dir_offset + SECURITY_DIRECTORY_INDEX as usize * 8;
    if directory_count <= SECURITY_DIRECTORY_INDEX || optional.len() < security_entry + 8 {
        return Ok(file_len);
    }

    // Unlike other PE data directories, IMAGE_DIRECTORY_ENTRY_SECURITY stores a raw file offset.
    let cert_offset = u64::from(read_u32_le(&optional[security_entry..security_entry + 4]));
    if cert_offset == 0 {
        return Ok(file_len);
    }
    if cert_offset > file_len {
        return Err(format!(
            "PE security directory offset {cert_offset} is past end of file ({file_len})"
        ));
    }
    Ok(cert_offset)
}

/// Extracts and verifies the stored-only ZIP archive described by `trailer` into `target_dir`.
///
/// All entry paths, sizes, and SHA-256 digests are verified before moving files into
/// `target_dir`, so a corrupt or tampered archive leaves `target_dir` unchanged.
pub fn extract_archive<R: Read + Seek>(
    reader: &mut R,
    trailer: Trailer,
    target_dir: &Path,
) -> Result<Extracted, String> {
    let archive = read_stored_zip(reader, trailer)?;
    let host_sha256 = parse_host_sha256(&archive.comment)?;

    let mut by_name: HashMap<&str, &ZipEntry> = HashMap::with_capacity(archive.entries.len());
    for entry in &archive.entries {
        validate_entry_name(&entry.name)?;
        if by_name.insert(entry.name.as_str(), entry).is_some() {
            return Err(format!("duplicate archive entry {:?}", entry.name));
        }
    }

    if !by_name.contains_key("Vellum.exe") {
        return Err("installer archive is missing Vellum.exe".to_owned());
    }
    let manifest_entry = by_name
        .get("seed/manifest.json")
        .copied()
        .ok_or("installer archive is missing seed/manifest.json")?;
    if manifest_entry.size > MAX_MANIFEST_BYTES {
        return Err(format!(
            "seed/manifest.json is too large ({} bytes)",
            manifest_entry.size
        ));
    }
    let manifest_bytes = read_entry_bytes(reader, trailer, manifest_entry)?;
    let parsed_manifest = manifest::parse(&manifest_bytes)
        .map_err(|error| format!("seed/manifest.json is invalid: {error}"))?;
    // `parse` checks only the layout. The updater's path rules (no device names such as `NUL`,
    // no trailing dot or space, no two paths equal but for case) are what keep a seed file from
    // opening a Windows device or overwriting another, and every `seed/` entry must be one of
    // these paths.
    manifest::check_paths(&parsed_manifest)
        .map_err(|error| format!("seed/manifest.json is invalid: {error}"))?;
    let manifest_files = validate_seed_entries(&archive.entries, &parsed_manifest)?;

    fs::create_dir_all(target_dir).map_err(|error| {
        format!(
            "could not create install folder {}: {error}",
            target_dir.display()
        )
    })?;
    let staging = StagingDir::create(target_dir)?;

    for entry in &archive.entries {
        let dest = staging.path().join(relative_path(&entry.name));
        let digest = extract_entry(reader, trailer, entry, &dest)?;
        if entry.name == "Vellum.exe" {
            if !digest.eq_ignore_ascii_case(&host_sha256) {
                return Err(format!(
                    "Vellum.exe SHA-256 mismatch: expected {host_sha256}, got {digest}"
                ));
            }
        } else if let Some(rel) = entry.name.strip_prefix("seed/")
            && let Some(spec) = manifest_files.get(rel)
            && !digest.eq_ignore_ascii_case(&spec.sha256)
        {
            return Err(format!(
                "{} SHA-256 mismatch: expected {}, got {digest}",
                entry.name, spec.sha256
            ));
        }
    }

    commit_staging(staging.path(), target_dir, &archive.entries)?;
    staging.cleanup();

    Ok(Extracted {
        host_exe: target_dir.join("Vellum.exe"),
        display_version: display_version_from_manifest(&parsed_manifest),
    })
}

/// Checks that every `seed/` entry matches `manifest` in path and size, and that every `base`
/// file in `manifest` is present in `entries`.
fn validate_seed_entries<'a>(
    entries: &[ZipEntry],
    parsed_manifest: &'a manifest::Manifest,
) -> Result<HashMap<&'a str, &'a manifest::File>, String> {
    let mut manifest_files: HashMap<&str, &manifest::File> =
        HashMap::with_capacity(parsed_manifest.files.len());
    for file in &parsed_manifest.files {
        if manifest_files.insert(file.path.as_str(), file).is_some() {
            return Err(format!(
                "seed/manifest.json lists {:?} more than once",
                file.path
            ));
        }
    }

    for entry in entries {
        if entry.name == "Vellum.exe"
            || entry.name == "seed/manifest.json"
            || entry.name == "seed/manifest.sig"
        {
            continue;
        }
        let rel = entry
            .name
            .strip_prefix("seed/")
            .ok_or_else(|| format!("unexpected archive entry {:?}", entry.name))?;
        let Some(spec) = manifest_files.get(rel) else {
            return Err(format!(
                "archive entry {:?} is not listed in seed/manifest.json",
                entry.name
            ));
        };
        if entry.size != spec.size {
            return Err(format!(
                "archive entry {:?} has size {} but manifest expects {}",
                entry.name, entry.size, spec.size
            ));
        }
    }

    let present_seed: HashSet<&str> = entries
        .iter()
        .filter_map(|entry| entry.name.strip_prefix("seed/"))
        .collect();
    for file in &parsed_manifest.files {
        if file.group == "base" && !present_seed.contains(file.path.as_str()) {
            return Err(format!(
                "installer archive is missing base seed file seed/{}",
                file.path
            ));
        }
    }
    Ok(manifest_files)
}

/// Checks whether `exe` lives directly inside `install_dir`.
pub(crate) fn is_in_install_dir(exe: &Path, install_dir: &Path) -> bool {
    let Some(exe_dir) = exe.parent() else {
        return false;
    };
    let (Ok(exe_canon), Ok(install_canon)) =
        (fs::canonicalize(exe_dir), fs::canonicalize(install_dir))
    else {
        return false;
    };
    if cfg!(windows) {
        exe_canon
            .to_string_lossy()
            .eq_ignore_ascii_case(&install_canon.to_string_lossy())
    } else {
        exe_canon == install_canon
    }
}

/// Formats `DisplayVersion` from a manifest's `built_at` date (`YYYY.MM.DD`), falling back to
/// its serial number.
fn display_version_from_manifest(manifest: &manifest::Manifest) -> String {
    let bytes = manifest.built_at.as_bytes();
    if bytes.len() >= 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return format!(
            "{}.{}.{}",
            &manifest.built_at[0..4],
            &manifest.built_at[5..7],
            &manifest.built_at[8..10]
        );
    }
    manifest.serial.to_string()
}

/// Parses `"host_sha256"` from the UTF-8 JSON zip comment.
fn parse_host_sha256(comment: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(comment)
        .map_err(|error| format!("installer archive comment is not valid JSON: {error}"))?;
    let sha = value
        .get("host_sha256")
        .and_then(serde_json::Value::as_str)
        .ok_or("installer archive comment is missing string field host_sha256")?;
    if sha.len() != 64 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "host_sha256 in archive comment is invalid: {sha:?}"
        ));
    }
    Ok(sha.to_ascii_lowercase())
}

/// Validates a zip entry name against path traversal, drive letters, absolute paths, and
/// unexpected top-level locations.
fn validate_entry_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.starts_with('/')
        || name.ends_with('/')
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(format!("archive entry name {name:?} is not a safe path"));
    }
    for component in name.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(format!("archive entry name {name:?} is not a safe path"));
        }
    }
    if name != "Vellum.exe" && !name.starts_with("seed/") {
        return Err(format!(
            "archive entry {name:?} must be Vellum.exe or under seed/"
        ));
    }
    Ok(())
}

/// Converts a validated `/`-separated archive entry name into a relative [`PathBuf`].
fn relative_path(name: &str) -> PathBuf {
    let mut path = PathBuf::new();
    for component in name.split('/') {
        path.push(component);
    }
    path
}

/// Temporary staging folder under `target_dir`, removed automatically on drop if extraction fails.
struct StagingDir(PathBuf);

/// 128 random bits as hex, from the per-process random keys of std's `RandomState`, which the
/// operating system seeds. Two hashers give distinct keys, so no dependency is needed.
fn random_suffix() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let high = RandomState::new().build_hasher().finish();
    let low = RandomState::new().build_hasher().finish();
    format!("{high:016x}{low:016x}")
}

/// Removes `dir` and its contents unless `dir` is a symlink or reparse point (a junction), which
/// `remove_dir_all` would follow out of the install folder.
fn remove_dir_unless_link(dir: &Path) {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return;
    };
    if is_link_or_reparse_point(&meta) {
        // A link is removed itself, never followed. A junction is removed as a directory.
        let _ = fs::remove_file(dir).or_else(|_| fs::remove_dir(dir));
        return;
    }
    let _ = fs::remove_dir_all(dir);
}

#[cfg(windows)]
fn is_link_or_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_REPARSE_POINT
    meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_link_or_reparse_point(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

impl StagingDir {
    fn create(target_dir: &Path) -> Result<StagingDir, String> {
        let dir = target_dir.join(format!(".vellum-install-staging-{}", random_suffix()));
        // `create_dir` fails if the name exists, so a planted folder or link is an error.
        fs::create_dir(&dir).map_err(|error| {
            format!("could not create staging folder {}: {error}", dir.display())
        })?;
        Ok(StagingDir(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn cleanup(self) {
        remove_dir_unless_link(&self.0);
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        remove_dir_unless_link(&self.0);
    }
}

/// Moves verified staged files into `target_dir`, replacing any existing files, all or nothing.
///
/// Each existing file is first renamed into `staging/.old`, then the staged file is renamed in.
/// On any error the moved-in files are removed and the set-aside files are renamed back, so the
/// old install is whole again. The set-aside files are deleted only when every rename succeeded
/// (they are inside `staging`, which the caller removes).
fn commit_staging(staging: &Path, target_dir: &Path, entries: &[ZipEntry]) -> Result<(), String> {
    let aside_root = staging.join(".old");
    let mut set_aside: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut moved_in: Vec<PathBuf> = Vec::new();
    let result = move_all(
        staging,
        target_dir,
        &aside_root,
        entries,
        &mut set_aside,
        &mut moved_in,
    );
    if result.is_err() {
        for dst in moved_in.iter().rev() {
            let _ = fs::remove_file(dst);
        }
        for (dst, old) in set_aside.iter().rev() {
            let _ = fs::rename(old, dst);
        }
    } else {
        let _ = fs::remove_dir_all(&aside_root);
    }
    result
}

fn move_all(
    staging: &Path,
    target_dir: &Path,
    aside_root: &Path,
    entries: &[ZipEntry],
    set_aside: &mut Vec<(PathBuf, PathBuf)>,
    moved_in: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for entry in entries {
        let rel = relative_path(&entry.name);
        let src = staging.join(&rel);
        let dst = target_dir.join(&rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "could not create install subfolder {}: {error}",
                    parent.display()
                )
            })?;
        }
        if dst.exists() {
            let old = aside_root.join(&rel);
            if let Some(parent) = old.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!("could not create folder {}: {error}", parent.display())
                })?;
            }
            fs::rename(&dst, &old).map_err(|error| {
                format!("could not replace existing file {}: {error}", dst.display())
            })?;
            set_aside.push((dst.clone(), old));
        }
        fs::rename(&src, &dst).map_err(|error| {
            format!(
                "could not move {} into {}: {error}",
                src.display(),
                dst.display()
            )
        })?;
        moved_in.push(dst);
    }
    Ok(())
}

pub(crate) fn read_u16_le(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes.try_into().expect("2-byte slice"))
}

pub(crate) fn read_u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().expect("4-byte slice"))
}

#[cfg(test)]
#[path = "selfinstall_tests.rs"]
mod tests;
