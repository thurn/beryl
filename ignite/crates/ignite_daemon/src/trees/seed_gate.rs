//! Seeding a ticket tree again just before `ignite land` runs its gate there.
//!
//! A tree is seeded when it is leased (see `seed.rs`), but a landing can come hours later. By
//! then the landing has rebased the tree onto a newer staging commit, and the gate may need a
//! product the ticket never built (an engine ticket whose gate selects client checks) or one
//! whose target directory the build ceiling cleared. In the week to 2026-12-05 the builds of
//! landing gates in ticket trees took 82 wall-hours, most of them building from nothing or from
//! a build many commits behind staging, while another tree held a build near the rebased
//! commit.
//!
//! So before each gate run in the ticket tree, the landing measures every donor against the
//! commit the gate is about to judge, as a lease does, and copies the best one when it leaves
//! strictly less to compile than the tree's own build ([`Trees::seed_for_gate`]). The tree's own
//! build is taken to match the commit the ticket had checked out before the landing rebased it,
//! since the session built its own edits there. Where copies are not clones, nothing is seeded.

use std::collections::BTreeSet;
use std::fs;

use ignite_core::ids::{Commit, TreeId};
use ignite_core::traits::Result;
use ignite_os::Native;
use ignite_os::clones::Clones as _;

use super::super::{BuildSlot, Trees};
use super::swap::{delete, set_aside, staging};
use super::{Seeded, Seeding};

impl Trees {
    /// Copies into `tree` the build of another tree that leaves the least to compile at `at`,
    /// the commit a landing's gate is about to judge there, when that is strictly less than what
    /// `tree`'s own build leaves. `built` is the commit `tree`'s own build is taken to match.
    /// Returns what was copied, or `None` when nothing was: copies here are not clones, no
    /// donor is warmer, or the copy failed, which leaves the tree's own build or, when it failed
    /// while swapping the directories in, no build.
    ///
    /// The copy runs on the calling thread, while every build in the tree waits for it
    /// ([`super::wait_until_seeded`]), so the gate starts only once it has ended.
    pub fn seed_for_gate(&self, tree: &TreeId, built: &Commit, at: &Commit) -> Option<Seeded> {
        let path = self.path(tree)?;
        if !Native.copies_are_clones(&path) {
            return None;
        }
        let seeding = Seeding::start(path, tree.clone());
        if let Err(error) = fs::create_dir_all(staging(&seeding.0)) {
            // Without it the seed still runs, but a restart during it is not resumed.
            eprintln!("ignite: {tree}'s seed is not marked on disk: {error}");
        }
        self.seed_marked(seeding, tree, at, Some(built))
    }

    /// Runs the seed that `seeding` marks, measuring donors against `tip` (see [`Trees::seed`]),
    /// then drops the mark and deletes the seed directory. Logs what was copied or why nothing
    /// was, and returns what was copied.
    pub(super) fn seed_marked(
        &self,
        seeding: Seeding,
        tree: &TreeId,
        tip: &Commit,
        built: Option<&Commit>,
    ) -> Option<Seeded> {
        let started = self.inner.clock.now();
        let seeded: Result<Option<Seeded>> = self.seed_slot(tree, tip, built).and_then(|slot| {
            let Some(_slot) = slot else {
                return Ok(None);
            };
            let seeded = self.seed(&seeding, tree, tip, built)?;
            if seeded.is_some() {
                self.measure_build(tree, None);
            }
            Ok(seeded)
        });
        // Set aside before the mark is dropped, so a build that starts once it is gone finds no
        // seed directory, and deleted after, so no build waits for that.
        let left = set_aside(&staging(&seeding.0));
        drop(seeding);
        match left {
            Ok(Some(left)) => delete(left),
            Ok(None) => {}
            Err(error) => eprintln!("ignite: {tree}'s seed directory stays: {error}"),
        }
        let took = self.inner.clock.now().seconds_since(started);
        match seeded {
            Ok(Some(seeded)) => {
                eprintln!(
                    "ignite: {tree} starts from a copy of {}, made in {took:.1} s",
                    seeded.describe(tip)
                );
                Some(seeded)
            }
            Ok(None) => None,
            Err(error) => {
                eprintln!("ignite: {tree} was not seeded from another tree: {error}");
                None
            }
        }
    }
}

impl Trees {
    /// A build slot for seeding `tree`, clearing an idle tree other than the best donor when
    /// every slot is held. `None` when no donor leaves less to compile, or no slot can be had.
    ///
    /// The seed used to take only a free slot. With every slot held it copied nothing, and the
    /// tree's first build cleared an idle tree anyway, then compiled every crate from nothing:
    /// on 2026-12-09, 61 builds compiled nine tenths or more of their units that way, 12
    /// core-hours in 20.5 hours. Clearing the slot for the seed instead costs the same idle
    /// tree, and the build then starts from the donor's build.
    fn seed_slot(
        &self,
        tree: &TreeId,
        tip: &Commit,
        built: Option<&Commit>,
    ) -> Result<Option<BuildSlot>> {
        if let Some(slot) = self.take_build_slot(tree, &[], false)? {
            return Ok(Some(slot));
        }
        let Some(best) = self.donors(tree, tip, built)?.into_iter().next() else {
            return Ok(None);
        };
        self.take_build_slot_sparing(tree, &[], true, &BTreeSet::from([best.row.id]))
    }
}

impl Seeded {
    /// What was copied and how far it is from `tip`, as in "tree-02's out (built at 1a2b, 3
    /// commits and 12 files behind 4c5d, holding every product another tree holds)".
    pub fn describe(&self, tip: &Commit) -> String {
        format!(
            "{}'s {} (built at {}, {} commits and {} files behind {tip}, {})",
            self.donor,
            self.dirs.join(", "),
            self.built,
            self.behind,
            self.changed,
            if self.missing.is_empty() {
                "holding every product another tree holds".to_owned()
            } else {
                format!("never built {}", self.missing.join(", "))
            },
        )
    }
}
