//! Deleting the build outputs of crates that no Cargo workspace in the tree contains.
//!
//! After a crate was renamed or deleted, every tree kept its old outputs (about 20 GB a tree on
//! one machine), because the other cleaning passes only remove superseded builds of crates the
//! last build used, incremental caches and whole profiles. The ceiling cleaner then deleted the
//! live incremental caches and profiles, so the next build compiled cold, while the dead outputs
//! that no build would read again stayed.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{FINGERPRINTS, delete_unit, profile_dirs, remove_output, skipped};

const LOCK: &str = "Cargo.lock";
/// Cargo writes this file into every target directory it creates.
const CACHE_TAG: &str = "CACHEDIR.TAG";
/// The folders of a profile whose entries are named `<crate>-<hash>`, with an extension or a
/// `lib` prefix for some files.
const CRATE_FOLDERS: [&str; 3] = ["deps", "build", "incremental"];

/// Deletes, in every profile of `dirs`, the units, files and incremental caches whose crate
/// belongs to no package of any `Cargo.lock` in the tree. Returns whether anything was deleted.
///
/// The packages come from every lock file in the checkout that holds a directory, outside
/// hidden and target directories, since one workspace can build into another's target
/// directory. A lock file lists every package of its workspace, dependencies included. When a
/// lock file cannot be read, or the checkout has none, nothing is deleted: without the full
/// list, a live crate would look removed. Nothing a build can still use is deleted, so this
/// never invalidates a recorded build.
pub(super) fn sweep_removed(dirs: &[PathBuf]) -> io::Result<bool> {
    let mut targets = Vec::new();
    let mut roots = BTreeSet::new();
    for dir in dirs {
        let profiles = profile_dirs(dir);
        if profiles.is_empty() {
            continue;
        }
        let Some(root) = checkout(dir) else {
            continue;
        };
        roots.insert(root);
        targets.extend(profiles);
    }
    let mut packages = BTreeSet::new();
    for root in &roots {
        let mut locks = Vec::new();
        find_locks(root, dirs, &mut locks);
        if locks.is_empty() {
            return Ok(false);
        }
        for lock in locks {
            let Some(names) = read_packages(&lock) else {
                return Ok(false);
            };
            packages.extend(names);
        }
    }
    let mut deleted = false;
    for profile in targets {
        deleted |= sweep_profile(&profile, &packages)?;
    }
    Ok(deleted)
}

/// The nearest ancestor of `dir` that holds a `.git` entry: the checkout's top directory.
fn checkout(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .skip(1)
        .find(|parent| fs::symlink_metadata(parent.join(".git")).is_ok())
        .map(Path::to_owned)
}

/// Every lock file under `dir`, skipping symlinks, hidden directories, target directories and
/// the configured output directories.
fn find_locks(dir: &Path, outputs: &[PathBuf], locks: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    if outputs.iter().any(|output| output == dir)
        || fs::symlink_metadata(dir.join(CACHE_TAG)).is_ok()
    {
        return;
    }
    for entry in entries.filter_map(io::Result::ok) {
        let name = entry.file_name();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name == LOCK {
            locks.push(entry.path());
        } else if kind.is_dir() && !name.to_string_lossy().starts_with('.') {
            find_locks(&entry.path(), outputs, locks);
        }
    }
}

/// The package names a lock file lists, with `_` for `-`, or `None` when it cannot be read or
/// lists none.
fn read_packages(lock: &Path) -> Option<BTreeSet<String>> {
    let text = fs::read_to_string(lock).ok()?;
    let names: BTreeSet<String> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("name = \"")?.strip_suffix('"'))
        .map(normalize)
        .collect();
    (!names.is_empty()).then_some(names)
}

fn normalize(name: &str) -> String {
    name.replace('-', "_")
}

/// Deletes one profile's units of removed packages, then every remaining file whose crate no
/// live unit names.
///
/// A unit's fingerprint folder is named after its package, but its files in `deps/` and its
/// incremental cache are named after its target, which may differ: an integration test
/// `tests/sweep.rs` builds `deps/sweep-<hash>`, and a library can be renamed in its manifest.
/// The fingerprint folder records the target in each fingerprint file's name (`lib-<name>`,
/// `test-integration-test-<name>`), so every name a live unit's fingerprint files end with is
/// kept as well. That keeps some names that are not targets, such as `test`, which only means
/// a dead file with that name stays.
fn sweep_profile(profile: &Path, packages: &BTreeSet<String>) -> io::Result<bool> {
    let mut live = packages.clone();
    let mut dead = Vec::new();
    for unit in entries(&profile.join(FINGERPRINTS)) {
        let name = unit.file_name().unwrap_or_default().to_string_lossy();
        let Some(package) = crate_of(&name) else {
            continue;
        };
        if !packages.contains(&normalize(package)) {
            dead.push(name.into_owned());
            continue;
        }
        for file in entries(&unit) {
            let file = file.file_name().unwrap_or_default().to_string_lossy();
            if skipped(&file) || Path::new(file.as_ref()).extension().is_some() {
                continue;
            }
            live.extend(
                file.match_indices('-')
                    .map(|(i, _)| normalize(&file[i + 1..])),
            );
        }
    }
    let mut deleted = false;
    for name in dead {
        delete_unit(profile, &name)?;
        deleted = true;
    }
    for folder in CRATE_FOLDERS {
        for path in entries(&profile.join(folder)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if removed(&name, &live) {
                remove_output(&path)?;
                deleted = true;
            }
        }
    }
    Ok(deleted)
}

/// The crate of `<crate>-<hash>`, or `None` for a name without a hash.
fn crate_of(name: &str) -> Option<&str> {
    name.rsplit_once('-').map(|(name, _)| name)
}

/// Whether a file named `<crate>-<hash>`, with an optional extension and `lib` prefix, belongs
/// to a crate no live unit names. Hidden files and names without a hash are kept.
fn removed(file: &str, live: &BTreeSet<String>) -> bool {
    if file.starts_with('.') {
        return false;
    }
    let stem = file.split('.').next().unwrap_or(file);
    let Some(name) = crate_of(stem) else {
        return false;
    };
    let name = normalize(name);
    !live.contains(&name)
        && name
            .strip_prefix("lib")
            .is_none_or(|bare| !live.contains(bare))
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(io::Result::ok)
        .map(|entry| entry.path())
        .collect()
}
