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
use super::stream::Stream;
use super::{
    Fetch, MANIFEST, Manifest, Outcome, Outside, Pack, cargo_home, clear, find, free_bytes, home,
    outermost, place_outside, read_manifest, rustc_version, staging,
};
use crate::trees::seed::path_pair;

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
    let text = serde_json::to_string(&data).map_err(|e| format!("{}: {e}", path.display()))?;
    fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads the deferred `outside` entries saved beside `checkout`, if any.
pub(super) fn load_deferred(checkout: &Path) -> Option<DeferredOutside> {
    let text = fs::read_to_string(deferred_file(checkout)).ok()?;
    serde_json::from_str(&text).ok()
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
    } else if let Ok(text) = serde_json::to_string(&data) {
        let _ = fs::write(&path, text);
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
    let wanted: Vec<&Outside> = manifest
        .outside
        .iter()
        .filter(|entry| entry.families.iter().any(|f| f == family))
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
            },
            &commit,
            family,
            fetch,
        )
    }
}
