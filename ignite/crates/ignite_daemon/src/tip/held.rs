//! A round's coverage of the checks it selected, what a failed round carries to the next, and
//! whether `master` is held back (see "Tip verification" in `docs/ignite.md`).
//!
//! On 2026-12-09 `master` waited on four tip rounds in a row, of 17 to 57 minutes each, and
//! each round found failures the one before had not reached. A failed round stopped every
//! family but the one that failed, never reached the checks past its budget, and left nothing
//! for the next round to start with. So:
//!
//! - A failed round carries the checks it selected and did not run to the next round, which
//!   runs them before `master` moves whatever its budget (see `split`).
//! - While `master` is held back, a failed round stops no family and then runs the checks past
//!   the budget too (see `sweep`), so a single round reports every failure it can find.
//! - The round's record counts how many of its selected checks ran and how many a failure
//!   stopped, so `ignite status` tells a complete verdict from a partial one.

use std::collections::{HashMap, HashSet};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::ResultKey;

use super::families::{Elsewhere, FamilyBatches};
use super::meter::Tally;
use super::split::Split;
use super::{TipCheck, TipRun, TipVerifier};
use crate::server::Context;

impl TipVerifier {
    /// Whether `master` has been held back from `tip` for `[tip] held_minutes`: the oldest
    /// landing past `master` (at `last`) was committed at least that long ago. When the
    /// landings or their dates cannot be read, `master` does not count as held.
    pub(super) fn master_held(&self, ctx: &Context, last: &Commit, tip: &Commit) -> bool {
        if last == tip {
            return false;
        }
        let Ok(landings) = self.work.landings(ctx, last, tip) else {
            return false;
        };
        let Some(oldest) = landings.first().and_then(|landing| landing.commits.last()) else {
            return false;
        };
        ctx.git.committed_at(&ctx.repo, oldest).is_ok_and(|landed| {
            ctx.clock.now().seconds_since(landed) >= ctx.config.tip.held_minutes * 60.0
        })
    }

    /// Records in the round's budget how many of the checks it selected to run before `master`
    /// moves have a verdict, and how many a failure kept from running; and remembers those for
    /// the next round when `failed`. A round that did not fail clears what it carried, since it
    /// ran or rescored every check it selected. Checks left to other machines are neither.
    ///
    /// A round with no budget (its scoring failed, or its candidate was replaced before it
    /// could fix a selection) carries nothing, because it selected nothing: every check it
    /// listed ran before `master` moves only for want of a selection. On 2026-12-11 one such
    /// round on jarvis listed about 180,000 checks, ran 68,000, failed, and carried the other
    /// 116,000 as required checks. Every later round on that machine then had to run about
    /// 90,000 of them before `master` could move. Each was ended by a newer tip after running
    /// 10,000 to 20,000, so no round there could move `master` until about six hours later.
    pub(super) fn note_selected(
        &mut self,
        tally: &mut Tally,
        split: &Split<'_>,
        verdicts: &HashMap<ResultKey, TipRun>,
        elsewhere: &Elsewhere,
        failed: bool,
    ) {
        let left_elsewhere: HashSet<&CheckName> = elsewhere.values().flatten().collect();
        let (ran, unrun): (Vec<&TipCheck>, Vec<&TipCheck>) = split
            .within
            .iter()
            .chain(&split.recheck)
            .copied()
            .filter(|check| check.runnable && !left_elsewhere.contains(&check.check))
            .partition(|check| {
                verdicts
                    .get(&check.key)
                    .is_some_and(|run| run.outcome != Outcome::Incomplete)
            });
        let stopped = if failed { unrun.len() } else { 0 };
        if let Some(budget) = tally.budget.as_mut() {
            budget.selected_ran = super::verify::count(ran.len());
            budget.stopped = super::verify::count(stopped);
            budget.master_held = self.held_back;
        }
        self.carried = if failed && split.budget.is_some() {
            unrun
                .iter()
                .filter(|check| check.reuse)
                .map(|check| check.check.clone())
                .collect()
        } else {
            HashSet::new()
        };
    }

    /// Moves the families holding a check carried from a failed round to the front of `queue`,
    /// keeping the order otherwise. A failure in a family that ran first would otherwise stop
    /// the carried checks a second time.
    pub(super) fn carried_first(&self, queue: &mut [FamilyBatches]) {
        if self.carried.is_empty() {
            return;
        }
        queue.sort_by_key(|(_, batches)| {
            !batches
                .iter()
                .any(|(_, names)| names.iter().any(|name| self.carried.contains(name)))
        });
    }
}
