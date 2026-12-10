//! Clearing an idle tree's build directories so that a build in another tree can take its slot
//! (`Trees::take_slot`).
//!
//! Each clear is recorded as a `clean` tree event. It used to be only a daemon log line, so a
//! tree's next build compiled every crate from nothing and the records showed no cause: in the
//! 20.5 hours from 2026-12-09 06:00Z, 61 builds compiled nine tenths or more of their units
//! from nothing with no seed or cleanup recorded since the same product's previous build in the
//! tree, 12 of the fleet's 49 core-hours of such compiles.

use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};

use ignite_core::ids::TreeId;
use ignite_core::traits::Result;
use ignite_store::local::{rows, trees as store};

use super::super::{Locked, Trees, disk};
use super::{invalidate_artifacts, try_exclusive, uses_ordinary_slot};

/// The `family` of the `clean` tree event that records a clear.
const RECLAIM_FAMILY: &str = "build directories for a build slot";

impl Trees {
    /// The free or unheld tree among the occupied `rows` that a build clears for its slot,
    /// locked for the deletion; only an ordinary tree when `ordinary_full`, and never one named
    /// in `spare`.
    pub(super) fn reclaim_candidate(
        &self,
        locked: &Locked,
        rows: &mut [rows::Tree],
        ordinary_full: bool,
        spare: &BTreeSet<String>,
    ) -> Result<Option<(rows::Tree, File)>> {
        // Evict free ticket and idle trees before landing trees, which tip verification and
        // foreground landings reuse every round.
        rows.sort_by(|a, b| {
            uses_ordinary_slot(b)
                .cmp(&uses_ordinary_slot(a))
                .then_with(|| a.last_used.cmp(&b.last_used))
                .then_with(|| a.id.cmp(&b.id))
        });
        for row in rows.iter().filter(|row| {
            (!ordinary_full || uses_ordinary_slot(row))
                && !spare.contains(&row.id)
                && Self::reclaimable(locked, row)
        }) {
            if let Some(guard) = try_exclusive(Path::new(&row.path))?
                && self.tree_processes_clear(&disk::id_of(row)?, Path::new(&row.path))?
            {
                return Ok(Some((row.clone(), guard)));
            }
        }
        Ok(None)
    }

    pub(super) fn finish_reclaim(
        &self,
        mut row: rows::Tree,
        mut guard: File,
        id: &TreeId,
        directories: &[PathBuf],
        unheld: bool,
    ) -> Result<()> {
        self.inner.builds.forget(id);
        let cleared = invalidate_artifacts(&mut guard).and_then(|()| {
            directories
                .iter()
                .try_for_each(|dir| disk::remove_output(dir))
        });
        if unheld {
            store::State::Free.as_str().clone_into(&mut row.state);
            row.leased_at = None;
            row.branch = None;
            row.owner = None;
            eprintln!("ignite: reclaimed unheld leased tree {id} for a build slot");
        }
        row.built_commit = None;
        drop(guard);
        let restored = self.put_back(&row);
        self.lock().build_space.reclaiming = false;
        restored?;
        cleared?;
        // The bytes are not measured: walking a whole target directory before deleting it
        // would add minutes of disk reads to the build waiting for the slot.
        self.record_tree_event(
            &self.lock(),
            id,
            "clean",
            Some(RECLAIM_FAMILY.to_owned()),
            None,
            None,
        );
        self.report_cleanup(format!("cleared {id}'s build directories for a build slot"));
        Ok(())
    }
}
