//! What a failure leads to once its culprit search ends: a revert, or a regression ticket.
//!
//! - **Reverts** follow `[revert]` ("A broken build is reverted" in `docs/ignite.md`), for a
//!   culprit that is a ticket's landing not yet reverted:
//!   - `broken_build` reverts the culprit of a failed build check at once;
//!   - `replayed` reverts at once for a non-build check before `master` moves that is proven (it
//!     is protected or has a recorded product catch), has no open regression and whose culprit
//!     was replayed over an older base;
//!   - `stall_minutes` reverts for a proven non-build check before `master` moves once the
//!     oldest landing `master` lacks has waited that long, if the check still fails at the tip
//!     on a defect the culprit brought and `master` still lacks the culprit; until then the failure gets its regression ticket;
//!   - `on_regression` reverts any failure's culprit at once: `"always"` for every check,
//!     `"product"` for a proven one (the same proof the stall rule asks for).
//! - Before any revert, the daemon runs the failed check at the tip once more and reverts only
//!   when it fails again (`ignite_daemon/src/tip/revert.rs`). Here the check fails again when a
//!   defect at the failed commit makes it fail: a failure that was a flake failing twice is not
//!   confirmed, and gets its regression ticket. The extra run's cost is left out, since it is one
//!   check among a round's many. A round reverts at most [`MAX_REVERTS`] landings, as the daemon's
//!   round does; the failures past that get regression tickets. A stall revert made after the
//!   round ended counts toward no round's cap, as the daemon's stall reverts are made by a later
//!   round of their own.
//! - A revert is a new commit on `staging` with the culprit's files and areas and no defect; the
//!   defects part fixes the culprit's defects at it. The culprit's ticket is ready again and the
//!   agents part replays its redo. Open regressions that name the culprit are closed (their
//!   deferred checks switched on, since the revert removed the fault), and so is each one's
//!   ticket unless a worker holds it.
//! - **Regressions.** A failure that is not reverted files a P0 regression ticket, not product
//!   work, unless one is open for that check. A check whose culprit is the culprit of an open
//!   regression joins that regression's ticket instead ("Failing checks share as few tickets as
//!   they can" in `docs/ignite.md`); it is still logged as a regression of its own, as the hub's
//!   `regressions` table has a row per check. The hub's limit of three open regression tickets is
//!   not modelled: past it the hub adds checks to an open ticket, which changes which worker fixes
//!   a check but not whether one does. With `[upkeep] defer_unproven` the check is switched off
//!   when its regression is filed if it is not a build check, not protected and has no recorded
//!   product catch, and switched on again when the regression's ticket lands (the defects part
//!   closes the regression then).

use crate::defects::Subject;
use crate::events::{CommitId, Effects, Event, FiledKind, Logged};
use crate::scenario::RevertOn;
use crate::state::{Landing, OpenRegression, SimCommit, State, TicketStatus};
use crate::time::{SimTime, Span};

use super::{Found, Tip, TipParts};

/// The most landings one round reverts, as the daemon's `tip::revert::MAX_REVERTS`.
pub(super) const MAX_REVERTS: usize = 3;

/// A stall revert waiting for `master` to have waited long enough.
#[derive(Clone, Debug)]
pub(super) struct Stall {
    culprit: CommitId,
    check: String,
    due: SimTime,
}

impl Tip {
    /// Acts on the end of `check`'s culprit search: reverts `culprit` or files a regression.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blame(
        &mut self,
        now: SimTime,
        machine: usize,
        check: &str,
        family: &str,
        culprit: Option<CommitId>,
        found: Found,
        in_round: bool,
        confirmed: bool,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let capped = in_round
            && self.machines[machine]
                .round
                .as_ref()
                .is_some_and(|r| r.reverts >= MAX_REVERTS);
        let rules = state.scenario.revert.clone();
        let build = self.catalog.is_build(family);
        let proven = self.catalog.proven(state, check);
        let open = state.regressions.iter().any(|r| r.check == check);
        let landing = culprit
            .filter(|c| !self.reverted.contains(c))
            .and_then(|c| state.staging.get(c.0 as usize))
            .and_then(|c| match c.landing {
                Landing::Ticket { replayed, .. } => Some((c.id, replayed)),
                Landing::Revert { .. } => None,
            });
        if let Some((culprit, replayed)) = landing.filter(|_| confirmed && !capped) {
            let at_once = (build && found == Found::Build && rules.broken_build)
                || (!build
                    && found == Found::Before
                    && rules.replayed
                    && proven
                    && !open
                    && replayed)
                || match rules.on_regression {
                    RevertOn::Never => false,
                    RevertOn::Product => proven,
                    RevertOn::Always => true,
                };
            let stall = (!build && found == Found::Before && proven)
                .then(|| rules.stall_minutes.value())
                .flatten()
                .map(|minutes| oldest_waiting(state) + Span::from_secs_f64(minutes * 60.0));
            if at_once || stall.is_some_and(|due| due <= now) {
                self.revert(now, culprit, state, fx);
                if in_round && let Some(round) = &mut self.machines[machine].round {
                    round.reverts += 1;
                }
                return;
            }
            if let Some(due) = stall {
                self.stalls.push(Stall {
                    culprit,
                    check: check.to_owned(),
                    due,
                });
                fx.schedule(due, Event::TipRoundStep(self.machines[machine].id));
            }
        }
        file_regression(now, check, culprit, build, proven, state, fx);
    }

    /// Reverts the stalls that are due, when their check still fails at the tip.
    pub(super) fn stalls_due(
        &mut self,
        now: SimTime,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let (due, waiting): (Vec<Stall>, Vec<Stall>) = std::mem::take(&mut self.stalls)
            .into_iter()
            .partition(|s| s.due <= now);
        self.stalls = waiting;
        for stall in due {
            let Some(tip) = state.tip() else {
                continue;
            };
            let behind = state.master.is_none_or(|m| m < stall.culprit);
            // The culprit's own defect must still fail the check: a later landing's defect that
            // the same check catches does not make the culprit guilty.
            let fails = parts
                .defects
                .failing(state, Subject::Commit(tip), &stall.check)
                .into_iter()
                .any(|d| parts.defects.get(d).commit == Some(stall.culprit));
            if behind && fails && !self.reverted.contains(&stall.culprit) {
                self.revert(now, stall.culprit, state, fx);
            }
        }
    }

    /// Adds a commit to `staging` that reverts `culprit`, and reopens its ticket.
    fn revert(&mut self, now: SimTime, culprit: CommitId, state: &mut State, fx: &mut Effects) {
        let Some(original) = state.staging.get(culprit.0 as usize) else {
            return;
        };
        let id = CommitId(u32::try_from(state.staging.len()).unwrap_or(u32::MAX));
        let commit = SimCommit {
            id,
            landing: Landing::Revert { culprit },
            areas: original.areas.clone(),
            files: original.files.clone(),
            defects: Vec::new(),
            at: now,
        };
        let landing = original.landing;
        state.staging.push(commit);
        self.reverted.insert(culprit);
        self.stalls.retain(|s| s.culprit != culprit);
        fx.log(
            now,
            Logged::Reverted {
                culprit,
                revert: id,
            },
        );
        fx.schedule(now, Event::StagingMoved(id));
        if let Landing::Ticket { ticket, .. } = landing
            && let Some(t) = state.tickets.get_mut(&ticket)
        {
            t.status = TicketStatus::Ready;
            fx.schedule(now, Event::TicketReady(ticket));
        }
        for regression in state.close_regressions(|r| r.culprit == Some(culprit)) {
            if let Some(t) = state.tickets.get_mut(&regression.ticket)
                && !matches!(t.status, TicketStatus::Claimed(_))
            {
                t.status = TicketStatus::Closed;
            }
        }
    }
}

/// When the oldest commit `master` lacks reached `staging`.
fn oldest_waiting(state: &State) -> SimTime {
    let oldest = state.master.map_or(0, |m| m.0 as usize + 1);
    state.staging.get(oldest).map_or(SimTime(0), |c| c.at)
}

/// Files `check`'s regression ticket unless one is open, and defers an unproven check.
#[allow(clippy::too_many_arguments)]
fn file_regression(
    now: SimTime,
    check: &str,
    culprit: Option<CommitId>,
    build: bool,
    proven: bool,
    state: &mut State,
    fx: &mut Effects,
) {
    if state.regressions.iter().any(|r| r.check == check) {
        return;
    }
    let shared = culprit.and_then(|c| {
        state
            .regressions
            .iter()
            .find(|r| r.culprit == Some(c))
            .map(|r| r.ticket)
    });
    let deferred = state.scenario.upkeep.defer_unproven
        && !build
        && !proven
        && state.checks.get(check).is_some_and(|r| r.on);
    let ticket = shared.unwrap_or_else(|| {
        let ticket = state.file_ticket(
            format!("regression {check}"),
            false,
            0,
            FiledKind::Regression,
        );
        fx.log(
            now,
            Logged::TicketFiled {
                ticket,
                kind: FiledKind::Regression,
            },
        );
        fx.schedule(now, Event::TicketReady(ticket));
        ticket
    });
    state.regressions.push(OpenRegression {
        check: check.to_owned(),
        ticket,
        culprit,
        filed: now,
        deferred,
    });
    fx.log(
        now,
        Logged::RegressionFiled {
            check: check.to_owned(),
            culprit,
            ticket,
        },
    );
    if deferred && let Some(record) = state.checks.get_mut(check) {
        record.on = false;
    }
}
