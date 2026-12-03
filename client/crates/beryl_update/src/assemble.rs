//! Building a version's folder from the store.

use std::fs;
use std::io;
use std::path::{Component, Path};

use crate::atomic::write_atomic;
use crate::paths::{Layout, MANIFEST, is_name};

/// Puts the stored file `from` at `to`: a hard link where the filesystem allows one, and
/// otherwise a copy. A file already at `to` is replaced.
///
/// # Errors
///
/// When neither a link nor a copy can be made.
pub fn link_or_copy(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    match fs::remove_file(to) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map(|_| ())
}

/// Builds the folder of version `sha`: each of `files`, a path relative to the folder and the
/// SHA-256 of a file already in the store, is linked or copied from the store; then the
/// manifest's signature is written, and the manifest itself last, so that a folder with a
/// manifest is complete. Rebuilding a folder removes its manifest first.
///
/// # Errors
///
/// When `sha`, a hash or a relative path is not a valid name (a path must stay inside the
/// folder), or when a file cannot be placed or written.
pub fn assemble(
    layout: &Layout,
    sha: &str,
    files: &[(&str, &str)],
    manifest: &[u8],
    signature: &[u8],
) -> io::Result<()> {
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidInput, what.to_owned());
    if !is_name(sha) {
        return Err(invalid(&format!("bad version name {sha:?}")));
    }
    let folder = layout.version(sha);
    match fs::remove_file(folder.join(MANIFEST)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    for &(relative, hash) in files {
        if !is_name(hash) || !inside(Path::new(relative)) {
            return Err(invalid(&format!("bad file {relative:?} ({hash:?})")));
        }
        link_or_copy(&layout.stored(hash), &folder.join(relative))?;
    }
    write_atomic(&folder.join("manifest.sig"), signature)?;
    write_atomic(&folder.join(MANIFEST), manifest)
}

/// Whether `relative` names a file inside a folder: no root, drive, `..` or `.`, and not the
/// manifest or its signature.
fn inside(relative: &Path) -> bool {
    let reserved = [MANIFEST, "manifest.sig"].map(Path::new);
    relative.components().next().is_some()
        && relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && !reserved.contains(&relative)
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
            &[("libberyl.dylib", "f1"), ("assets/pack.bin", "f2")],
            b"{}",
            b"sig",
        )
        .unwrap();
        assert!(layout.is_complete("aaa"));
        let folder = layout.version("aaa");
        assert_eq!(fs::read(folder.join("libberyl.dylib")).unwrap(), b"library");
        assert_eq!(fs::read(folder.join("assets/pack.bin")).unwrap(), b"assets");
    }

    #[test]
    fn refuses_paths_outside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        for relative in ["../escape", "/etc/passwd", "", "manifest.json"] {
            let result = assemble(&layout, "aaa", &[(relative, "f1")], b"{}", b"");
            assert!(result.is_err(), "{relative:?}");
        }
        assert!(!layout.is_complete("aaa"));
    }
}
