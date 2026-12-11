//! Reusing the recordings of an earlier pack.
//!
//! Every pack build used to play every recording again, about 300 CPU-seconds, even when the
//! only change since the last pack was one card file that a few recordings play. So beside each
//! pack, `recordings-<hash>.reads` keeps the pack's [`Inputs`] (the hash of everything but the
//! card files, and each card file's own hash) and the modules of the cards each recording read,
//! as the recorder tells them ([`super::Recorder::reads`]). A new pack whose `base` matches an
//! earlier pack's copies each earlier recording that read no changed card file, and records the
//! rest. The interface checks' listing makes the same assumption, that a recording depends on
//! no card file but those of the cards it names.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::sources::Inputs;

/// The modules of the cards each recording read, by recording name, from either seat. `None`
/// when the recorder could not tell, so the recording is never reused.
pub type Reads = BTreeMap<String, Option<BTreeSet<String>>>;

/// What `recordings-<hash>.reads` holds.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Sidecar {
    pub inputs: Inputs,
    pub reads: Reads,
}

/// The sidecar of the pack at `pack`.
pub(super) fn path(pack: &Path) -> PathBuf {
    pack.with_extension("reads")
}

/// Writes the sidecar of the pack at `pack`, under a name of its own first, so that a reader
/// never sees part of it.
pub(super) fn write(pack: &Path, sidecar: &Sidecar) -> std::io::Result<()> {
    let target = path(pack);
    let temporary = target.with_extension(format!("reads.{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_vec(sidecar)?)?;
    fs::rename(&temporary, &target)
}

/// An earlier pack built from the same sources but for card files, which a new one can copy
/// recordings from.
pub(super) struct Previous {
    pub pack: PathBuf,
    pub bytes: Vec<u8>,
    reads: Reads,
    /// The modules of the cards whose files differ between the two, or that only one has.
    changed: BTreeSet<String>,
}

impl Previous {
    /// Of the packs in `dir` whose sidecar has `inputs`' base, the one with the fewest changed
    /// card files, if any.
    pub fn find(dir: &Path, inputs: &Inputs) -> Option<Self> {
        let mut best: Option<(PathBuf, Sidecar, BTreeSet<String>)> = None;
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let file = entry.path();
            if file.extension().is_none_or(|ext| ext != "reads") {
                continue;
            }
            let pack = file.with_extension("bin");
            let Some(sidecar) = fs::read(&file)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Sidecar>(&bytes).ok())
            else {
                continue;
            };
            if sidecar.inputs.base != inputs.base || !pack.is_file() {
                continue;
            }
            let changed = changed(&sidecar.inputs, inputs);
            if best
                .as_ref()
                .is_none_or(|(_, _, most)| changed.len() < most.len())
            {
                best = Some((pack, sidecar, changed));
            }
        }
        let (pack, sidecar, changed) = best?;
        let bytes = fs::read(&pack).ok()?;
        super::read(&bytes).ok()?;
        Some(Self {
            pack,
            bytes,
            reads: sidecar.reads,
            changed,
        })
    }

    /// Whether the earlier pack's recordings called `name` read no changed card file.
    pub fn reusable(&self, name: &str) -> bool {
        self.reads
            .get(name)
            .and_then(Option::as_ref)
            .is_some_and(|read| read.is_disjoint(&self.changed))
    }

    /// The names of the earlier pack's recordings that start with `prefix`.
    pub fn names(&self, prefix: &str) -> Vec<&str> {
        self.reads
            .range::<str, _>((
                std::ops::Bound::Included(prefix),
                std::ops::Bound::Unbounded,
            ))
            .map(|(name, _)| name.as_str())
            .take_while(|name| name.starts_with(prefix))
            .collect()
    }

    /// What the earlier pack's recordings called `name` read.
    pub fn reads(&self, name: &str) -> Option<BTreeSet<String>> {
        self.reads.get(name).cloned().flatten()
    }
}

/// The modules of the cards whose files differ between `a` and `b`.
fn changed(a: &Inputs, b: &Inputs) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (module, hash) in &a.cards {
        if b.cards.get(module) != Some(hash) {
            found.insert(module.clone());
        }
    }
    for module in b.cards.keys() {
        if !a.cards.contains_key(module) {
            found.insert(module.clone());
        }
    }
    found
}
