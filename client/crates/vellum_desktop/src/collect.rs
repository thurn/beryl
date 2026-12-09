//! Deletes old versions and stored files at a cold start, before the host opens a game library.
//!
//! An install that has updated many times keeps every old folder in `update/versions/` and every
//! downloaded file in `update/store/` until something deletes them. The policy of what to keep is
//! `vellum_update::cleanup`; this module runs it at the one moment the host knows that no
//! library is mapped in this process and no updater is downloading from it: after the launch
//! guard has chosen a version and before that version is loaded.

use std::io;
use std::path::PathBuf;

use vellum_update::{Current, VerifyError, cleanup};

use crate::library::{Source, Validator};

/// Deletes every version folder `current.json` does not keep and every stored file no kept
/// version's signed manifest lists, keeping `source`, the version this launch is about to load.
///
/// It holds the `current.json` writer lock throughout, so that the library of another running
/// host cannot record a newly accepted version between the read and the deletions. Everything
/// is best-effort: a file in use (a loaded library on Windows) or a kept manifest that cannot be
/// verified leaves files in place for the next launch, and the launch goes on.
pub fn collect(validator: &Validator, source: &Source) {
    let layout = validator.layout();
    if std::fs::symlink_metadata(layout.root()).is_err() {
        return;
    }
    let _lock = match layout.lock_current() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("update: current.json could not be locked, so nothing was deleted: {error}");
            return;
        }
    };
    let current = match Current::read(&layout.current_file()) {
        Ok(current) => current,
        Err(error) => {
            eprintln!("update: current.json could not be read, so nothing was deleted: {error}");
            return;
        }
    };
    // The version this launch loads is normally `current` or `previous`, which are kept anyway;
    // naming it here keeps it even when the guard chose it for another reason.
    let loaded: Vec<PathBuf> = match source {
        Source::Version(sha) => vec![layout.version(sha)],
        Source::Seed(_) => Vec::new(),
        #[cfg(feature = "test-hooks")]
        Source::Explicit(_) => Vec::new(),
    };
    let done = cleanup(layout, current.as_ref(), &loaded, |sha| {
        listed(validator, current.as_ref(), sha)
    });
    for path in &done.deleted {
        eprintln!("update: deleted {}", path.display());
    }
    for (path, error) in &done.failed {
        eprintln!("update: could not delete {}: {error}", path.display());
    }
}

/// The SHA-256 hashes of the stored files that the kept version `sha` lists, read from its
/// signed manifest, or `None` when they cannot be known, which keeps every stored file.
///
/// A kept version with no folder at all lists nothing: `current.json` names the seed's commit
/// when the seed runs, and the seed's files are inside the installed app, not in the store. The
/// exception is a version the updater accepted but has not finished building, since its
/// downloaded files are in the store waiting for its folder to be built.
fn listed(validator: &Validator, current: Option<&Current>, sha: &str) -> Option<Vec<String>> {
    let building = current.is_some_and(|current| {
        current
            .accepted
            .as_ref()
            .is_some_and(|accepted| accepted.sha == sha)
            && current.current != sha
    });
    let layout = validator.layout();
    match std::fs::symlink_metadata(layout.version(sha)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && !building => {
            return Some(Vec::new());
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            eprintln!("update: version {sha} could not be inspected: {error}");
            return None;
        }
        _ => {}
    }
    match validator.manifest_files(sha) {
        Ok(hashes) => Some(hashes),
        Err(VerifyError::Missing(what)) if building => {
            eprintln!("update: version {sha} is still being built ({what})");
            None
        }
        Err(error) => {
            eprintln!("update: the manifest of version {sha} could not be verified: {error}");
            None
        }
    }
}
