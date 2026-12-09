//! Building a version's folder from the store.

use std::fs;
use std::io;
use std::path::Path;

use crate::confined;
use crate::manifest::validate_paths;
use crate::paths::{Layout, MANIFEST, MANIFEST_SIG, is_name};

/// Puts the stored file `from` at `to`: a hard link where the filesystem allows one, and
/// otherwise a copy. A regular file already at `to` is replaced atomically. Refuses symbolic
/// links and reparse points at `from`, `to`, or `to`'s parent directory.
///
/// # Errors
///
/// When `from`, `to`, or `to`'s parent is a symbolic link or reparse point, or when neither a
/// link nor a copy can be made.
pub fn link_or_copy(from: &Path, to: &Path) -> io::Result<()> {
    let from_meta = fs::symlink_metadata(from)?;
    if confined::is_link_or_reparse(&from_meta) {
        return Err(confined::link_error(from));
    }
    if !from_meta.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", from.display()),
        ));
    }
    let dir = to.parent().unwrap_or(Path::new("."));
    confined::reject_link_dir(dir)?;
    fs::create_dir_all(dir)?;
    confined::reject_link_dir(dir)?;
    confined::reject_link_file(to)?;

    let prefix = to.file_name().unwrap_or_default().to_string_lossy();
    let (staged, dst) = confined::create_temp_file(dir, &prefix)?;
    drop(dst);
    let _ = fs::remove_file(&staged);
    if fs::hard_link(from, &staged).is_err() {
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        confined::apply_no_follow(&mut opts);
        let mut src = opts.open(from)?;
        confined::check_opened_regular(&src, from)?;
        let (temp, mut file) = confined::create_temp_file(dir, &prefix)?;
        let copy_res = (|| -> io::Result<()> {
            io::copy(&mut src, &mut file)?;
            file.sync_all()?;
            Ok(())
        })();
        drop(file);
        if let Err(error) = copy_res {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        if let Err(error) = confined::reject_link_file(to).and_then(|()| fs::rename(&temp, to)) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        confined::sync_dir(dir);
        return Ok(());
    }
    if let Err(error) = confined::reject_link_file(to).and_then(|()| fs::rename(&staged, to)) {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    confined::sync_dir(dir);
    Ok(())
}

/// Builds the folder of version `sha`: validates `sha`, every hash and the entire file list
/// before touching the filesystem, links or copies each file from the store without traversing
/// symbolic links or reparse points, writes `manifest.sig`, and writes `manifest.json` last.
/// Rebuilding a folder removes its manifest first.
///
/// # Errors
///
/// When `sha`, a hash or any relative path in `files` is invalid or conflicts with another, when
/// an update-controlled path traverses a symbolic link or reparse point, or when a file cannot
/// be placed or written.
pub fn assemble(
    layout: &Layout,
    sha: &str,
    files: &[(&str, &str)],
    manifest: &[u8],
    signature: &[u8],
) -> io::Result<()> {
    assemble_checked(layout, sha, files, manifest, signature, |_, _| Ok(()))
}

/// Like [`assemble`], but runs `verify(relative, hash)` on every materialized version file
/// before writing `manifest.sig` and `manifest.json`.
pub(crate) fn assemble_checked<F>(
    layout: &Layout,
    sha: &str,
    files: &[(&str, &str)],
    manifest: &[u8],
    signature: &[u8],
    verify: F,
) -> io::Result<()>
where
    F: Fn(&str, &str) -> io::Result<()>,
{
    let invalid = |what: String| io::Error::new(io::ErrorKind::InvalidInput, what);
    if !is_name(sha) {
        return Err(invalid(format!("bad version name {sha:?}")));
    }
    for &(relative, hash) in files {
        if !is_name(hash) {
            return Err(invalid(format!("bad file {relative:?} ({hash:?})")));
        }
    }
    validate_paths(files.iter().map(|&(relative, _)| relative))
        .map_err(|path| invalid(format!("bad file path {path:?}")))?;

    let manifest_rel = Layout::version_rel(sha, MANIFEST);
    let sig_rel = Layout::version_rel(sha, MANIFEST_SIG);
    layout.remove_file_confined(&manifest_rel)?;
    for &(relative, hash) in files {
        let from_rel = Layout::stored_rel(hash);
        let to_rel = Layout::version_rel(sha, relative);
        layout.link_or_copy_confined(&from_rel, &to_rel)?;
    }
    for &(relative, hash) in files {
        verify(relative, hash)?;
    }
    layout.write_atomic_confined(&sig_rel, signature)?;
    layout.write_atomic_confined(&manifest_rel, manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_folder_from_the_store_with_the_manifest_last() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        fs::create_dir_all(layout.store()).unwrap();
        fs::write(layout.stored("f1"), "library").unwrap();
        fs::write(layout.stored("f2"), "assets").unwrap();
        assert!(!layout.is_complete("aaa"));
        assemble(
            &layout,
            "aaa",
            &[("libvellum.dylib", "f1"), ("assets/pack.bin", "f2")],
            b"{}",
            b"sig",
        )
        .unwrap();
        assert!(layout.is_complete("aaa"));
        let folder = layout.version("aaa");
        assert_eq!(
            fs::read(folder.join("libvellum.dylib")).unwrap(),
            b"library"
        );
        assert_eq!(fs::read(folder.join("assets/pack.bin")).unwrap(), b"assets");
    }

    #[test]
    fn refuses_paths_outside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        for relative in [
            "../escape",
            "/etc/passwd",
            "",
            "manifest.json",
            "MANIFEST.SIG",
            "CON.txt",
            "dir/NUL",
            "trailing.",
            "trailing ",
        ] {
            let result = assemble(&layout, "aaa", &[(relative, "f1")], b"{}", b"");
            assert!(result.is_err(), "{relative:?}");
        }
        assert!(!layout.is_complete("aaa"));
        assert!(!layout.version("aaa").exists());
    }

    #[test]
    fn validates_the_entire_file_list_before_creating_any_files() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        fs::create_dir_all(layout.store()).unwrap();
        fs::write(layout.stored("f1"), "library").unwrap();
        fs::write(layout.stored("f2"), "assets").unwrap();
        let result = assemble(
            &layout,
            "aaa",
            &[("good.bin", "f1"), ("GOOD.BIN", "f2")],
            b"{}",
            b"sig",
        );
        assert!(result.is_err());
        assert!(!layout.version("aaa").exists());

        let conflict = assemble(
            &layout,
            "aaa",
            &[("data/cards", "f1"), ("DATA/cards/ja.bin", "f2")],
            b"{}",
            b"sig",
        );
        assert!(conflict.is_err());
        assert!(!layout.version("aaa").exists());
    }
}
