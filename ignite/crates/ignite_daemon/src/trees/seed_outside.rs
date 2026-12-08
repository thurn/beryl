//! Unpacking deferred `outside` folders from a cloud build pack only when a family that needs
//! them is about to run.
//!
//! A pack may list `outside` folders that belong to specific check families (`Outside::families`).
//! The initial lease unpack and any later repack leave those folders out of the extraction so
//! sessions whose gates never run those families pay zero disk for them. The list of deferred
//! entries and the pack's commit are saved beside the checkout; when a family with uncached checks
//! matches an entry, [`Trees::unpack_cloud_outside`] checks free space against that entry's
//! unpacked size and extracts only the needed folder.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use ignite_core::ids::{Commit, TreeId};
use serde::{Deserialize, Serialize};

use super::super::Trees;
use super::fit::{Fit, Shortfall, fit, is_required};
use super::lookup::{ANCESTORS, find, recent};
use super::stream::Stream;
use super::{
    Fetch, Found, MANIFEST, Manifest, Outcome, Outside, Pack, cargo_home, clear, fetch, free_bytes,
    home, outermost, place_outside, read_manifest, rustc_version, staging, unpack_in,
};
use crate::trees::seed::path_pair;
use ignite_git::refs;

/// Result of partitioning `outside` folders and checking disk fit for a pack unpack.
pub(super) struct FitPlan<'a> {
    pub deferred: Vec<&'a Outside>,
    pub left_out: Vec<String>,
    pub shortfall: Option<Shortfall>,
}

/// Partitions `manifest.outside` into deferred family-gated entries and active entries, runs
/// [`fit`] on the active folders (allowing active `outside` folders to be dropped when disk is
/// short), and returns a [`FitPlan`] or `Err(skip_reason)`.
pub(super) fn plan_fit<'a>(
    manifest: &'a Manifest,
    targets: &[String],
    required: &[String],
    free: Option<u64>,
) -> Result<FitPlan<'a>, String> {
    let deferred: Vec<&Outside> = manifest
        .outside
        .iter()
        .filter(|entry| !entry.families.is_empty())
        .collect();
    let deferred_dirs: HashSet<&str> = deferred.iter().map(|e| e.dir.as_str()).collect();
    let active_sizes: Vec<(String, u64)> = manifest
        .sizes
        .iter()
        .filter(|(dir, _)| !deferred_dirs.contains(dir.as_str()))
        .cloned()
        .collect();
    // Every active folder in the pack may be left out when disk is short except checkout target
    // directories whose workspace `required` names. Active `outside` folders (whose names have no
    // `/`, so `is_required` would mistake them for a root workspace target) and any pack folder
    // not listed in `targets` stay droppable.
    let droppable: Vec<String> = active_sizes
        .iter()
        .filter(|(dir, _)| !(targets.contains(dir) && is_required(dir, required)))
        .map(|(dir, _)| dir.clone())
        .collect();
    let shortfall = match fit(&active_sizes, &droppable, free) {
        Fit::All => None,
        Fit::Without(shortfall) => Some(shortfall),
        Fit::Nothing(reason) => return Err(reason),
    };
    let mut left_out: Vec<String> = shortfall
        .iter()
        .flat_map(|s| s.left_out.iter().map(|(dir, _)| dir.clone()))
        .collect();
    for entry in &deferred {
        if !left_out.contains(&entry.dir) {
            left_out.push(entry.dir.clone());
        }
    }
    Ok(FitPlan {
        deferred,
        left_out,
        shortfall,
    })
}

/// What a pack unpack deferred for later family-gated extraction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DeferredOutside {
    pub commit: String,
    pub entries: Vec<DeferredEntry>,
}

/// One deferred `outside` entry from `cloud-pack.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DeferredEntry {
    pub dir: String,
    pub families: Vec<String>,
}

/// The file beside `checkout` holding the deferred `outside` entries of its last unpacked pack.
fn deferred_file(checkout: &Path) -> PathBuf {
    let name = checkout
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    checkout.with_file_name(format!(".{name}.cloud-pack-outside.json"))
}

/// Saves the deferred `outside` entries for `checkout`, or removes the file when none were
/// deferred.
pub(super) fn save_deferred(
    checkout: &Path,
    commit: &Commit,
    entries: &[&Outside],
) -> Result<(), String> {
    let path = deferred_file(checkout);
    if entries.is_empty() {
        let _ = fs::remove_file(&path);
        return Ok(());
    }
    let data = DeferredOutside {
        commit: commit.as_str().to_owned(),
        entries: entries
            .iter()
            .map(|e| DeferredEntry {
                dir: e.dir.clone(),
                families: e.families.clone(),
            })
            .collect(),
    };
    write_deferred(checkout, &data).map_err(|error| format!("{}: {error}", path.display()))
}

fn write_deferred(checkout: &Path, data: &DeferredOutside) -> std::io::Result<()> {
    let path = deferred_file(checkout);
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_vec(data)?)?;
    fs::rename(temporary, path)
}

/// Reads the deferred `outside` entries saved beside `checkout`, if any.
pub(super) fn load_deferred(checkout: &Path) -> Option<DeferredOutside> {
    let text = fs::read_to_string(deferred_file(checkout)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Makes an evicted output eligible for the same on-demand restore as a deferred output.
pub(super) fn defer_again(
    checkout: &Path,
    commit: &Commit,
    entry: DeferredEntry,
) -> std::io::Result<()> {
    let mut data = load_deferred(checkout)
        .filter(|data| data.commit == commit.as_str())
        .unwrap_or_else(|| DeferredOutside {
            commit: commit.as_str().to_owned(),
            entries: Vec::new(),
        });
    if !data.entries.iter().any(|prior| prior.dir == entry.dir) {
        data.entries.push(entry);
        write_deferred(checkout, &data)?;
    }
    Ok(())
}

/// Removes entries whose `dir` is in `placed` from the deferred file beside `checkout`.
fn mark_placed(checkout: &Path, placed_dirs: &HashSet<String>) {
    let Some(mut data) = load_deferred(checkout) else {
        return;
    };
    data.entries
        .retain(|entry| !placed_dirs.contains(&entry.dir));
    let path = deferred_file(checkout);
    if data.entries.is_empty() {
        let _ = fs::remove_file(&path);
    } else {
        let _ = write_deferred(checkout, &data);
    }
}

/// Unpacks only the `outside` folders matching `family` from the pack of `commit`, leaving out
/// every other folder in the pack so disk usage is bounded to the requested folder(s).
pub(super) fn unpack_outside(
    pack: &Pack,
    commit: &Commit,
    family: &str,
    fetch: &Fetch<'_>,
) -> Result<Outcome, String> {
    let checkout = pack.checkout;
    let Some(found) = find(pack.url, checkout, commit, None, fetch)? else {
        return Ok(Outcome::Skipped(format!(
            "the mirror has no pack of {commit} for family {family}"
        )));
    };
    let staging = staging(checkout);
    clear(&staging)?;
    let result = unpack_outside_in(pack, &found, family, &staging);
    let _ = fs::remove_dir_all(&staging);
    result
}

fn unpack_outside_in(
    pack: &Pack,
    found: &super::Found,
    family: &str,
    staging: &Path,
) -> Result<Outcome, String> {
    let mut stream = Stream::start(pack.url, &found.parts, staging)?;
    let manifest = match read_manifest(&stream.first_member(MANIFEST)?, found, pack.rustc)? {
        Ok(manifest) => manifest,
        Err(reason) => return Ok(Outcome::Skipped(reason)),
    };
    // An older pack may lack family tags for a folder the checkout explicitly deferred.
    let deferred = load_deferred(pack.checkout);
    let wanted: Vec<&Outside> = manifest
        .outside
        .iter()
        .filter(|entry| {
            entry.families.iter().any(|f| f == family)
                || deferred.as_ref().is_some_and(|data| {
                    data.entries.iter().any(|wanted| {
                        wanted.dir == entry.dir && wanted.families.iter().any(|f| f == family)
                    })
                })
        })
        .collect();
    if wanted.is_empty() {
        return Ok(Outcome::Skipped(format!(
            "the pack of {} has no outside folder for family {family}",
            found.commit
        )));
    }
    let wanted_dirs: HashSet<&str> = wanted.iter().map(|e| e.dir.as_str()).collect();
    let wanted_sizes: Vec<(String, u64)> = manifest
        .sizes
        .iter()
        .filter(|(dir, _)| wanted_dirs.contains(dir.as_str()))
        .cloned()
        .collect();
    // Check that the requested outside folder(s) fit in free space before writing anything.
    // Nothing is droppable here because we are extracting only what this family asked for.
    if let Fit::Nothing(reason) = fit(&wanted_sizes, &[], (pack.free)(staging)) {
        return Ok(Outcome::Skipped(reason));
    }
    // Exclude every folder in the pack except the requested outside folder(s).
    let mut exclude: Vec<String> = outermost(pack.dirs);
    for (dir, _) in &manifest.sizes {
        if !wanted_dirs.contains(dir.as_str()) && !exclude.contains(dir) {
            exclude.push(dir.clone());
        }
    }
    for entry in &manifest.outside {
        if !wanted_dirs.contains(entry.dir.as_str()) && !exclude.contains(&entry.dir) {
            exclude.push(entry.dir.clone());
        }
    }
    let new = staging.join("new");
    fs::create_dir_all(&new).map_err(|e| format!("{}: {e}", new.display()))?;
    let bytes = stream.extract_rest(&new, &exclude)?;
    let checkout = ignite_os::paths::canonicalize(pack.checkout)
        .unwrap_or_else(|_| pack.checkout.to_path_buf());
    let manifest_cargo_home = Path::new(manifest.cargo_home.trim_end_matches('/'));
    let mut pairs = vec![path_pair(
        Path::new(manifest.root.trim_end_matches('/')),
        &checkout,
    )];
    if super::pack_cargo_home(pack.checkout).is_none() {
        pairs.push(path_pair(manifest_cargo_home, pack.cargo_home));
    }
    let filtered = Manifest {
        outside: wanted.into_iter().cloned().collect(),
        ..manifest
    };
    let placed = place_outside(pack, &filtered, &new, staging, &pairs)?;
    let placed_dirs: HashSet<String> = wanted_dirs.into_iter().map(str::to_owned).collect();
    mark_placed(pack.checkout, &placed_dirs);
    Ok(Outcome::Unpacked {
        commit: found.commit.clone(),
        behind: found.behind,
        bytes,
        dirs: Vec::new(),
        touched: 0,
        outside: placed,
        shortfall: None,
    })
}

impl Trees {
    /// Whether `tree`'s last unpacked pack deferred an `outside` folder for `family`.
    /// Pure local file read (no network).
    pub fn has_deferred_outside(&self, tree: &TreeId, family: &str) -> bool {
        let Some(checkout) = self.path(tree) else {
            return false;
        };
        load_deferred(&checkout).is_some_and(|data| {
            data.entries
                .iter()
                .any(|entry| entry.families.iter().any(|f| f == family))
        })
    }

    /// Unpacks the deferred `outside` folder(s) for `family` from the mirror at `url`.
    pub fn unpack_cloud_outside(
        &self,
        tree: &TreeId,
        url: &str,
        family: &str,
        fetch: &Fetch<'_>,
    ) -> Result<Outcome, String> {
        let checkout = self
            .path(tree)
            .ok_or_else(|| format!("tree {tree} has no path"))?;
        let _command = super::lock_for_pack(&checkout, tree)?;
        let Some(data) = load_deferred(&checkout) else {
            return Ok(Outcome::Skipped(
                "no deferred outside folders for this checkout".to_owned(),
            ));
        };
        if !data
            .entries
            .iter()
            .any(|entry| entry.families.iter().any(|f| f == family))
        {
            return Ok(Outcome::Skipped(format!(
                "no deferred outside folder for family {family}"
            )));
        }
        let Some(_tools) = self
            .lock_outside_tools(family)
            .map_err(|error| error.to_string())?
        else {
            return Ok(Outcome::Skipped(format!(
                "the tool for {family} is using its outside cache"
            )));
        };
        let commit = Commit::new(&data.commit).map_err(|e| e.to_string())?;
        let _step = crate::steps::during(format!(
            "unpacking the cloud build pack's folder for {family}"
        ));
        let rustc = rustc_version(&checkout)?;
        unpack_outside(
            &Pack {
                url: url.trim_end_matches('/'),
                checkout: &checkout,
                dirs: &self.inner.config.keep.get(),
                rustc: &rustc,
                cargo_home: &cargo_home()?,
                home: &home()?,
                built: None,
                required: &[],
                free: &free_bytes,
                fallback: None,
            },
            &commit,
            family,
            fetch,
        )
    }

    /// Checks whether a cloud build pack exists on `url` for `tree`'s commit (or its nearest
    /// first-parent ancestors, falling back to `fallback`) and fits the free disk under `required`
    /// (`[pool.cloud] repack_paths`), without extracting its files.
    pub fn probe_cloud_pack(
        &self,
        tree: &TreeId,
        url: &str,
        required: &[String],
        fallback: Option<&Commit>,
    ) -> Result<PackProbe, String> {
        let checkout = self
            .path(tree)
            .ok_or_else(|| format!("tree {tree} has no path"))?;
        let built = self
            .row(tree)
            .ok()
            .and_then(|row| row.built_commit)
            .and_then(|commit| Commit::new(&commit).ok());
        let rustc = rustc_version(&checkout)?;
        probe(&Pack {
            url: url.trim_end_matches('/'),
            checkout: &checkout,
            dirs: &self.inner.config.keep.get(),
            rustc: &rustc,
            cargo_home: &cargo_home()?,
            home: &home()?,
            built: built.as_ref(),
            required,
            free: &free_bytes,
            fallback,
        })
    }
}

/// What a preflight probe found for a tree's cloud build pack, without extracting it.
#[derive(Debug, PartialEq, Eq)]
pub enum PackProbe {
    /// The checkout's recorded build is already as new as the nearest pack on the mirror.
    UpToDate { built: Commit, pack: Commit },
    /// A compatible pack exists and fits the free disk (possibly leaving out non-required
    /// target directories when disk is short).
    Fits {
        commit: Commit,
        behind: usize,
        shortfall: Option<Shortfall>,
    },
    /// No usable pack exists or it does not fit the free disk, for the reason given.
    Unusable(String),
}

/// Checks whether a compatible build pack exists for `pack.checkout`'s HEAD commit (falling back
/// to `pack.fallback` when `HEAD` has no usable pack) and fits the free disk, reading only the
/// pack's manifest member without extracting any target directories.
pub fn probe(pack: &Pack) -> Result<PackProbe, String> {
    probe_with(pack, &fetch)
}

pub(super) fn probe_with(pack: &Pack, fetch: &Fetch<'_>) -> Result<PackProbe, String> {
    Ok(with_pack(pack, fetch, |found| {
        Ok(match probe_found(pack, found)? {
            PackProbe::Unusable(reason) => Err(reason),
            outcome => Ok(outcome),
        })
    })?
    .unwrap_or_else(PackProbe::Unusable))
}

fn probe_found(pack: &Pack, found: &Found) -> Result<PackProbe, String> {
    let checkout = pack.checkout;
    if let Some(built) = pack.built
        && refs::is_ancestor(checkout, &found.commit, built).unwrap_or(false)
    {
        return Ok(PackProbe::UpToDate {
            built: built.clone(),
            pack: found.commit.clone(),
        });
    }
    let stage = staging(checkout);
    clear(&stage)?;
    let result = (|| {
        let mut stream = Stream::start(pack.url, &found.parts, &stage)?;
        let manifest = match read_manifest(&stream.first_member(MANIFEST)?, found, pack.rustc)? {
            Ok(manifest) => manifest,
            Err(reason) => return Ok(PackProbe::Unusable(reason)),
        };
        let targets = outermost(pack.dirs);
        match plan_fit(&manifest, &targets, pack.required, (pack.free)(&stage)) {
            Ok(planned) => Ok(PackProbe::Fits {
                commit: found.commit.clone(),
                behind: found.behind,
                shortfall: planned.shortfall,
            }),
            Err(reason) => Ok(PackProbe::Unusable(reason)),
        }
    })();
    let _ = fs::remove_dir_all(&stage);
    result
}

/// Finds, checks and unpacks the pack for `pack.checkout`'s commit, falling back to
/// `pack.fallback` when `HEAD` has no usable pack (missing, incompatible, or too large for the
/// free disk).
pub(super) fn unpack(pack: &Pack) -> Result<Outcome, String> {
    unpack_with(pack, &fetch)
}

pub(super) fn unpack_with(pack: &Pack, fetch: &Fetch<'_>) -> Result<Outcome, String> {
    Ok(with_pack(pack, fetch, |found| {
        if let Some(skip) = up_to_date(pack, found) {
            return Ok(Ok(Outcome::Skipped(skip)));
        }
        Ok(match unpack_staged(pack, found)? {
            Outcome::Skipped(reason) => Err(reason),
            outcome @ Outcome::Unpacked { .. } => Ok(outcome),
        })
    })?
    .unwrap_or_else(Outcome::Skipped))
}

/// Try the nearby pack, then published packs farther back on HEAD's first-parent line. If those
/// cannot be used, keep the explicit fallback ref's nearby search for saved branches. The inner
/// error is a compatibility or disk-fit reason that lets the search continue.
fn with_pack<T>(
    pack: &Pack,
    fetch: &Fetch<'_>,
    check: impl Fn(&Found) -> Result<Result<T, String>, String>,
) -> Result<Result<T, String>, String> {
    let checkout = pack.checkout;
    let leased = refs::head(checkout).map_err(|e| e.to_string())?;
    let mut tried = HashSet::new();
    let mut unusable = None;
    if let Some(found) = find(pack.url, checkout, &leased, None, fetch)? {
        match check(&found)? {
            Ok(outcome) => return Ok(Ok(outcome)),
            Err(reason) => unusable = Some(reason),
        }
        tried.insert(found.commit);
    }
    for found in recent(pack.url, checkout, &leased, None, fetch) {
        match check(&found)? {
            Ok(outcome) => return Ok(Ok(outcome)),
            Err(reason) => {
                unusable.get_or_insert(reason);
                tried.insert(found.commit);
            }
        }
    }
    if let Some(fallback) = pack.fallback.filter(|fb| *fb != &leased)
        && let Some(found) = find(pack.url, checkout, fallback, None, fetch)?
        && !tried.contains(&found.commit)
    {
        return check(&found);
    }
    Ok(Err(unusable.unwrap_or_else(|| {
        missing_pack_reason(&leased, pack.fallback)
    })))
}

fn up_to_date(pack: &Pack, found: &Found) -> Option<String> {
    let built = pack.built?;
    refs::is_ancestor(pack.checkout, &found.commit, built)
        .unwrap_or(false)
        .then(|| {
            format!(
                "the checkout's build, at {built}, is as new as the pack of {}",
                found.commit
            )
        })
}

fn unpack_staged(pack: &Pack, found: &Found) -> Result<Outcome, String> {
    let stage = staging(pack.checkout);
    clear(&stage)?;
    let result = unpack_in(pack, found, &stage, || Ok(()));
    let _ = fs::remove_dir_all(&stage);
    result
}

pub(super) fn missing_pack_reason(leased: &Commit, fallback: Option<&Commit>) -> String {
    match fallback.filter(|fb| *fb != leased) {
        Some(fb) => format!(
            "the mirror has no pack of {leased} or {fb} or of their nearby first-parent ancestors, \
             and no recent indexed pack on the checkout's first-parent line"
        ),
        None => format!(
            "the mirror has no pack of {leased} or of its {ANCESTORS} nearby first-parent \
             ancestors or in the recent index"
        ),
    }
}
