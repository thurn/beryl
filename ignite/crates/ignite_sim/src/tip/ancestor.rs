//! Moving `master` to an ancestor of a failed tip, as "Tip verification" in `docs/ignite.md`
//! says ("When a required check fails, the round still reports the failure...") and the daemon's
//! `TipVerifier::recover_ancestor` in `ignite_daemon/src/tip/ancestor.rs` does. That code reads
//! git and the hub's stored results, so it is modelled here.
//!
//! - When a round fails before `master` moves, it looks back through up to
//!   [`LOOKBACK_LANDINGS`] landings before the earliest culprit its searches named, or before the
//!   failed tip itself when they named none, newest first. It moves `master` to the first whose
//!   required checks all have a passing result for their exact inputs, and stops there. Nothing
//!   moves when a named culprit is at or before `master`, as the daemon gives up when a culprit is
//!   outside the range from `master` to the tip.
//! - A check's required set is the round's ([`super::round`]): every check it verifies on its
//!   platform except those it runs after `master` moves.
//! - A check has a passing result for a commit's exact inputs when it passed at some commit
//!   (the newest the part knows) with the same inputs as that commit (`ResultCache::unchanged`,
//!   which reads the result cache's draws), and no defect at that commit makes it fail. The
//!   second condition keeps the model consistent where the cache's draws say that a landing which
//!   brought a defect left the check's inputs alone.
//! - The ancestor counts as passed on the round's platform alone. `master` moves to the newest
//!   commit every tip platform has passed, as for a passing round, so with several platforms the
//!   others must have passed it or a later commit. The daemon's coverage rules, which let one
//!   platform move `master` while another owes native checks, are not modelled.
//! - The move runs no check, so it logs no instructions before the move.
//! - When nothing qualifies and the culprit is known, the daemon asks the hub to verify the
//!   newest ancestor as a candidate of its own. That round is not modelled: `master` waits for
//!   the next tip that passes, a revert or a fix, so the model's `master` lag is an upper bound
//!   in that case.

use crate::defects::Subject;
use crate::events::{CommitId, Effects};
use crate::state::State;
use crate::time::SimTime;

use super::round::Round;
use super::{Tip, TipParts};

/// How many landings before the earliest failing one are looked at, as the daemon's
/// `LOOKBACK_LANDINGS`.
pub(super) const LOOKBACK_LANDINGS: usize = 8;

impl Tip {
    /// After `round` on `machine` failed, moves `master` to the newest qualifying ancestor.
    pub(super) fn recover_ancestor(
        &mut self,
        now: SimTime,
        machine: usize,
        round: &Round,
        state: &mut State,
        parts: &TipParts<'_>,
        fx: &mut Effects,
    ) {
        let first = state.master.map_or(0, |m| m.0 + 1);
        let named: Vec<CommitId> = round.culprits.iter().flatten().copied().collect();
        if named.iter().any(|c| c.0 < first || *c > round.commit) {
            return;
        }
        let before = named.into_iter().min().unwrap_or(round.commit);
        let found = (first..before.0)
            .rev()
            .take(LOOKBACK_LANDINGS)
            .map(CommitId)
            .find(|&candidate| {
                round
                    .required
                    .iter()
                    .all(|check| self.passes_at(check, candidate, state, parts))
            });
        if let Some(candidate) = found {
            self.pass_master(now, machine, candidate, 0.0, state, fx);
        }
    }

    /// Whether `check` has a passing result for `commit`'s exact inputs, as the module header
    /// says.
    fn passes_at(
        &self,
        check: &str,
        commit: CommitId,
        state: &State,
        parts: &TipParts<'_>,
    ) -> bool {
        self.ran
            .get(check)
            .and_then(|r| r.passed)
            .is_some_and(|passed| parts.builds.cache.unchanged(check, passed, commit))
            && parts
                .defects
                .failing(state, Subject::Commit(commit), check)
                .is_empty()
    }
}
