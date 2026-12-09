//! Measure a tree's output bytes and stop cleaning as soon as it has room to build again.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use super::{
    FINGERPRINTS, objects, profile_dirs, remove_output, removed::sweep_removed, sweep_superseded,
    sweep_unused, traced_units,
};

pub(in crate::trees) struct Measurement {
    pub bytes: io::Result<u64>,
    /// Fingerprint folders used by the last successful Cargo command, including fresh units.
    pub fingerprints: BTreeSet<PathBuf>,
}

impl Measurement {
    pub(in crate::trees) fn read(dirs: &[PathBuf], log: Option<&Path>) -> Self {
        Self {
            bytes: size(dirs),
            fingerprints: log.map_or_else(BTreeSet::new, fingerprints),
        }
    }
}

/// Outputs are paths within the checkout. Reject symlink ancestors before traversing a path,
/// and count nested outputs only once when measuring.
pub(in crate::trees) fn directories(tree: &Path, outputs: &BTreeSet<String>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for output in outputs {
        let relative = Path::new(output);
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            continue;
        }
        let path = tree.join(relative);
        if relative.ancestors().skip(1).any(|parent| {
            fs::symlink_metadata(tree.join(parent)).is_ok_and(|meta| meta.is_symlink())
        }) {
            continue;
        }
        dirs.push(path);
    }
    dirs
}

pub(in crate::trees) fn size(dirs: &[PathBuf]) -> io::Result<u64> {
    Size::Private.measure(dirs)
}

#[derive(Clone, Copy)]
pub(in crate::trees) enum Size {
    Private,
    Logical,
}

impl Size {
    pub(in crate::trees) fn measure(self, dirs: &[PathBuf]) -> io::Result<u64> {
        match self {
            Self::Private => measure(dirs, private_file_bytes()),
            Self::Logical => measure(dirs, |_, meta| meta.len()),
        }
    }
}

fn measure(
    dirs: &[PathBuf],
    mut file_bytes: impl FnMut(&Path, &fs::Metadata) -> u64,
) -> io::Result<u64> {
    dirs.iter()
        .filter(|path| {
            !dirs
                .iter()
                .any(|parent| parent != *path && path.starts_with(parent))
        })
        .try_fold(0_u64, |sum, path| {
            bytes(path, &mut file_bytes).map(|bytes| sum.saturating_add(bytes))
        })
}

fn bytes(path: &Path, file_bytes: &mut impl FnMut(&Path, &fs::Metadata) -> u64) -> io::Result<u64> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if meta.is_dir() {
        // A build measuring another product's output can see Cargo replace a directory
        // between reading its metadata and opening it.
        let mut entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error),
        };
        return entries.try_fold(0_u64, |sum, entry| {
            bytes(&entry?.path(), file_bytes).map(|bytes| sum.saturating_add(bytes))
        });
    }
    Ok(if meta.is_file() {
        file_bytes(path, &meta)
    } else {
        0
    })
}

#[cfg(not(target_os = "macos"))]
fn private_file_bytes() -> impl FnMut(&Path, &fs::Metadata) -> u64 {
    |_, meta| meta.len()
}

#[cfg(target_os = "macos")]
fn private_file_bytes() -> impl FnMut(&Path, &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt as _;

    let mut hard_links = BTreeSet::new();
    move |path, meta| {
        // Cargo hard-links top-level outputs to their copies in deps.
        if meta.nlink() > 1 && !hard_links.insert((meta.dev(), meta.ino())) {
            return 0;
        }
        ignite_os::system::private_file_bytes(path).unwrap_or(meta.len())
    }
}

/// Cargo logs the path it opens for every unit's fingerprint, even on a fresh build.
/// Only clean variants of profiles represented in this trace. A Cargo version that emits
/// no identifiable paths, or a build that failed, supplies no evidence to delete variants.
fn fingerprints(log: &Path) -> BTreeSet<PathBuf> {
    let Ok(file) = fs::File::open(log) else {
        return BTreeSet::new();
    };
    let mut used = BTreeSet::new();
    for line in BufReader::new(file)
        .lines()
        .map_while(std::result::Result::ok)
    {
        if line.starts_with("$ ") {
            // Express appends each command to one log.
            used.clear();
        }
        if let Some((_, path)) =
            line.split_once("cargo::core::compiler::fingerprint: fingerprint at: ")
            && let Some(unit) = Path::new(path.trim()).parent()
            && unit.is_absolute()
            && unit
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == FINGERPRINTS)
        {
            used.insert(unit.to_owned());
        }
    }
    used
}

#[derive(Clone, Copy)]
enum Pass {
    Removed,
    Replaced,
    Variants,
    Profiles,
    Incremental,
    RemainingProfiles,
    All,
}

impl Pass {
    fn label(self) -> &'static str {
        match self {
            Self::Removed => "outputs of crates no workspace contains",
            Self::Replaced => "replaced objects and builds",
            Self::Variants => "stale Cargo fingerprint variants",
            Self::Incremental => "incremental caches",
            Self::Profiles => "least recently built profiles",
            Self::RemainingProfiles => "remaining profiles",
            Self::All => "build directories",
        }
    }

    /// Cleans every directory. `excess` is how many bytes must go to get under the target.
    fn clean<E: From<io::Error>>(
        self,
        dirs: &[PathBuf],
        used: &BTreeSet<PathBuf>,
        excess: u64,
        size: Size,
        before_delete: &mut impl FnMut() -> Result<(), E>,
    ) -> Result<bool, E> {
        match self {
            Self::Removed => return Ok(sweep_removed(dirs)?),
            Self::Incremental => return Ok(trim_incremental(dirs, excess, size)?),
            Self::Profiles => return trim_profiles(dirs, used, excess, size, before_delete),
            Self::RemainingProfiles => {
                return remove_oldest(
                    dirs.iter().flat_map(|dir| profile_dirs(dir)).collect(),
                    excess,
                    size,
                    before_delete,
                );
            }
            _ => (),
        }
        let mut deleted = false;
        for dir in dirs {
            match self {
                Self::Replaced => {
                    deleted |= objects::sweep_objects(dir).files > 0;
                    deleted |= !sweep_superseded(dir, used).is_empty();
                }
                Self::Variants => deleted |= sweep_unused(dir, used, before_delete)?,
                Self::Removed | Self::Incremental | Self::Profiles | Self::RemainingProfiles => {
                    unreachable!()
                }
                Self::All => match fs::symlink_metadata(dir) {
                    Ok(_) => {
                        before_delete()?;
                        remove_output(dir)?;
                        deleted = true;
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                    Err(error) => return Err(error.into()),
                },
            }
        }
        Ok(deleted)
    }
}

#[derive(Clone, Copy)]
pub(in crate::trees) enum CleanupMode {
    Routine,
    DiskPressure,
}

pub(in crate::trees) fn clean<E: From<io::Error>>(
    dirs: &[PathBuf],
    ceiling: u64,
    used: &BTreeSet<PathBuf>,
    size: Size,
    mode: CleanupMode,
    mut before_invalidate: impl FnMut() -> Result<(), E>,
    mut log: impl FnMut(&'static str, u64),
) -> Result<(), E> {
    let mut before = size.measure(dirs)?;
    if before <= ceiling {
        return Ok(());
    }
    // Below the ceiling is enough when the volume has headroom. Under disk pressure,
    // leave room for the next build to write outputs before cleanup is needed again.
    let target = match mode {
        CleanupMode::Routine => ceiling,
        CleanupMode::DiskPressure => ceiling - ceiling / 5,
    }
    .saturating_sub(1);
    // Keep recorded builds when only replaced outputs or incremental caches are removed.
    let mut invalidated = false;
    let mut before_delete = || -> Result<(), E> {
        if !invalidated {
            before_invalidate()?;
            invalidated = true;
        }
        Ok(())
    };
    // Incremental caches go before any profile. A profile holds recorded builds' outputs, and
    // deleting one (for example `debug` when a newer `clippy` profile is the one kept) made the
    // next build compile the workspace from scratch, while an incremental cache only speeds up
    // a compile. The outputs of removed crates go first of all, because no build reads them.
    for pass in [
        Pass::Removed,
        Pass::Replaced,
        Pass::Incremental,
        Pass::Variants,
        Pass::Profiles,
        Pass::RemainingProfiles,
        Pass::All,
    ] {
        if before <= target {
            break;
        }
        // Record space recovered even when a pass stops partway through on an error.
        let result = pass.clean(dirs, used, before - target, size, &mut before_delete);
        let after = size.measure(dirs)?;
        if after < before || !matches!(result, Ok(false)) {
            log(pass.label(), before.saturating_sub(after));
        }
        result?;
        before = after;
    }
    Ok(())
}

/// Reclaims non-destructive outputs ([`Pass::Removed`], [`Pass::Replaced`] and
/// [`Pass::Incremental`]) from `dirs` until `needed` bytes have been freed or every pass has run. Never invalidates recorded
/// builds. Returns the total bytes freed.
pub(in crate::trees) fn reclaim(
    dirs: &[PathBuf],
    needed: u64,
    used: &BTreeSet<PathBuf>,
    size: Size,
    mut log: impl FnMut(&'static str, u64),
) -> io::Result<u64> {
    if needed == 0 {
        return Ok(0);
    }
    let start = size.measure(dirs)?;
    let target = start.saturating_sub(needed);
    let mut before = start;
    let mut noop = || -> io::Result<()> { Ok(()) };
    for pass in [Pass::Removed, Pass::Replaced, Pass::Incremental] {
        if before <= target {
            break;
        }
        let result = pass.clean(dirs, used, before - target, size, &mut noop);
        let after = size.measure(dirs)?;
        if after < before || !matches!(result, Ok(false)) {
            log(pass.label(), before.saturating_sub(after));
        }
        result?;
        before = after;
    }
    Ok(start.saturating_sub(before))
}

/// Deletes the incremental caches used longest ago until `excess` bytes are gone.
///
/// Every edit recompiles the crates it touches, and rustc writes a new session directory in
/// each such crate's cache (`<profile>/incremental/<crate>-<hash>/s-<session>`). Deleting all
/// the caches whenever a tree went over its ceiling made the next build of the crate being
/// worked on compile it from scratch, so the caches of the crates compiled most recently go
/// last. A cache never changes what rustc builds, only how fast, so keeping one cannot
/// change a check's result.
fn trim_incremental(dirs: &[PathBuf], excess: u64, size: Size) -> io::Result<bool> {
    let mut caches = Vec::new();
    for dir in dirs {
        for profile in profile_dirs(dir) {
            let Ok(entries) = fs::read_dir(profile.join("incremental")) else {
                continue;
            };
            for entry in entries {
                caches.push(entry?.path());
            }
        }
    }
    remove_oldest(caches, excess, size, &mut || Ok(()))
}

/// Deletes whole profile directories (`<target>/<profile>` or `<target>/<triple>/<profile>`),
/// the one written longest ago first, until `excess` bytes are gone.
///
/// When the earlier passes left a tree above its cleaning target, the next pass used to delete
/// every build directory, even when the tree was already back under its ceiling. A tree seeded
/// from a donor near the ceiling then lost the copy it had just received, and its next build
/// compiled the whole workspace from nothing. A tree's profiles are mostly independent builds
/// (`debug`, `release`, `clippy`, an iOS simulator target), and a ticket usually builds only one
/// or two of them, so the profiles nobody has built recently go first and the one in use is
/// usually kept. Cargo rebuilds a deleted profile from source the next time a command needs it,
/// so this changes how long a build takes, never what it produces.
fn trim_profiles<E: From<io::Error>>(
    dirs: &[PathBuf],
    used: &BTreeSet<PathBuf>,
    excess: u64,
    size: Size,
    before_delete: &mut impl FnMut() -> Result<(), E>,
) -> Result<bool, E> {
    let mut old = Vec::new();
    for dir in dirs {
        let profiles = profile_dirs(dir);
        let traced: BTreeSet<_> = profiles
            .iter()
            .filter(|profile| !traced_units(profile, used).is_empty())
            .collect();
        let newest = traced
            .is_empty()
            .then(|| profiles.iter().max_by_key(|path| last_written(path)))
            .flatten();
        old.extend(
            profiles
                .iter()
                .filter(|profile| Some(*profile) != newest && !traced.contains(profile))
                .cloned(),
        );
    }
    remove_oldest(old, excess, size, before_delete)
}

/// Deletes `paths` in order of their [`last_written`] time, oldest first, until `excess` bytes
/// are gone.
fn remove_oldest<E: From<io::Error>>(
    paths: Vec<PathBuf>,
    excess: u64,
    size: Size,
    before_delete: &mut impl FnMut() -> Result<(), E>,
) -> Result<bool, E> {
    let mut entries = Vec::new();
    for path in paths {
        let bytes = size.measure(std::slice::from_ref(&path))?;
        if bytes > 0 {
            entries.push((last_written(&path), bytes, path));
        }
    }
    entries.sort();
    entries.dedup_by(|a, b| a.2 == b.2);
    let mut freed = 0_u64;
    for (_, size, path) in entries {
        if freed >= excess {
            break;
        }
        before_delete()?;
        remove_output(&path)?;
        freed = freed.saturating_add(size);
    }
    Ok(freed > 0)
}

/// The newest modification time of a path and its direct children. Rustc adds a session
/// directory to a crate's cache each time it compiles the crate, which updates both.
fn last_written(path: &Path) -> SystemTime {
    let modified = |path: &Path| {
        fs::symlink_metadata(path)
            .and_then(|meta| meta.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    let children = fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(Result::ok);
    children
        .map(|entry| modified(&entry.path()))
        .fold(modified(path), SystemTime::max)
}
