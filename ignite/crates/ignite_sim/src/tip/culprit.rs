//! Finding the culprit of a failed check, as "Finding the culprit" in `docs/ignite.md` says.
//!
//! - The candidates are the landings after the check's last pass (or after `master` as the round
//!   found it, for a check that has not passed since) up to the failed commit that touched the check family's inputs
//!   (`builds::cache`), or every landing in that range when none did. A landing that brought a
//!   defect the check detects at the failed commit is always a candidate, since the cache's
//!   draw for it is independent of where the defects are.
//! - One candidate is the culprit with nothing run. Otherwise the check runs at commits between
//!   them by bisection, at most [`MAX_RUNS`] runs. When no landing touched the inputs and the
//!   search narrows to the oldest landing, it first runs the check at the last verified commit;
//!   failing there, the search names no culprit. A search that runs out of runs names none.
//! - A run fails when a defect at that commit has the check as a detector. Runs in a search are
//!   not flaky: the daemon's search reruns a failure as any run does, and a flake that fails
//!   twice in a row is rare enough to leave out.
//! - A round's searches report what they named to the round, which looks for an ancestor to
//!   move `master` to when it fails (`ancestor.rs`).
//! - A run costs the check and the incremental builds of the products its family needs, from
//!   the failed commit back to the run's commit, on the machine that saw the failure.

use crate::defects::Subject;
use crate::events::{CommitId, Effects};
use crate::state::State;
use crate::time::SimTime;
use crate::world::Verb;

use super::{Found, Job, Tip, TipParts, plan};

/// The most runs one search makes.
pub(super) const MAX_RUNS: u32 = 10;

/// A culprit search in progress.
#[derive(Debug)]
pub(super) struct Search {
    machine: usize,
    check: String,
    family: String,
    failed_at: CommitId,
    found: Found,
    /// The search belongs to the machine's round at `failed_at`, which waits for it.
    in_round: bool,
    candidates: Vec<CommitId>,
    /// The culprit is among `candidates[lo..=hi]`.
    lo: usize,
    hi: usize,
    runs: u32,
    /// No landing in the range touched the check's inputs.
    untouched: bool,
    /// The last verified commit, which an untouched search runs at before naming the oldest.
    base: Option<CommitId>,
    /// Whether the check failed at `base`, once run there.
    base_failed: Option<bool>,
    /// The commit of the run in progress.
    running: Option<CommitId>,
}

impl Search {
    /// The next commit to run the check at, or `None` when the search is over.
    fn next(&self) -> Option<CommitId> {
        if self.runs >= MAX_RUNS {
            return None;
        }
        if self.lo < self.hi {
            return Some(self.candidates[usize::midpoint(self.lo, self.hi)]);
        }
        if self.untouched && self.lo == 0 && self.candidates.len() > 1 && self.base_failed.is_none()
        {
            return self.base;
        }
        None
    }

    /// The landing the search names, if it names one.
    fn culprit(&self) -> Option<CommitId> {
        if self.lo < self.hi || self.base_failed == Some(true) {
            return None;
        }
        self.candidates.get(self.lo).copied()
    }
}

impl Tip {
    /// Starts the search for the culprit of `check`'s failure at `commit`, found by `machine`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_search(
        &mut self,
        now: SimTime,
        machine: usize,
        commit: CommitId,
        check: &str,
        found: Found,
        in_round: bool,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let family = self.catalog.family(state, check).to_owned();
        // A round that moved `master` to `commit` remembers where it was before.
        let master = self.machines[machine]
            .round
            .as_ref()
            .filter(|r| r.commit == commit)
            .map_or(state.master, |r| r.last_master);
        let base = self
            .ran
            .get(check)
            .and_then(|r| r.passed)
            .filter(|p| *p < commit)
            .or(master.filter(|m| *m < commit));
        let first = base.map_or(0, |b| b.0 + 1);
        let range: Vec<CommitId> = (first..=commit.0).map(CommitId).collect();
        // A landing that brought a defect this check detects changed what the check reads, whatever
        // the cache's draw for the family says: the draw models inputs, the defect is the fact.
        let brought: Vec<CommitId> = parts
            .defects
            .failing(state, Subject::Commit(commit), check)
            .into_iter()
            .filter_map(|d| parts.defects.get(d).commit)
            .collect();
        let touched: Vec<CommitId> = range
            .iter()
            .copied()
            .filter(|c| brought.contains(c) || parts.builds.cache.family_touched(*c, &family))
            .collect();
        let untouched = touched.is_empty();
        let candidates = if untouched { range } else { touched };
        let id = self.next_search;
        self.next_search += 1;
        self.searches.insert(
            id,
            Search {
                machine,
                check: check.to_owned(),
                family,
                failed_at: commit,
                found,
                in_round,
                hi: candidates.len().saturating_sub(1),
                lo: 0,
                candidates,
                runs: 0,
                untouched,
                base,
                base_failed: None,
                running: None,
            },
        );
        if in_round && let Some(round) = &mut self.machines[machine].round {
            round.searching += 1;
        }
        self.search_on(now, id, state, parts, fx);
    }

    /// A run of search `id` finished.
    pub(super) fn search_run_done(
        &mut self,
        now: SimTime,
        id: u32,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let Some(search) = self.searches.get_mut(&id) else {
            return;
        };
        let Some(at) = search.running.take() else {
            return;
        };
        let fails = !parts
            .defects
            .failing(state, Subject::Commit(at), &search.check)
            .is_empty();
        search.runs += 1;
        if search.lo >= search.hi && search.base == Some(at) {
            search.base_failed = Some(fails);
        } else if fails {
            search.hi = usize::midpoint(search.lo, search.hi);
        } else {
            search.lo = usize::midpoint(search.lo, search.hi) + 1;
        }
        self.search_on(now, id, state, parts, fx);
    }

    /// Starts search `id`'s next run, or ends it and acts on what it found.
    fn search_on(
        &mut self,
        now: SimTime,
        id: u32,
        state: &mut State,
        parts: &mut TipParts<'_>,
        fx: &mut Effects,
    ) {
        let Some(search) = self.searches.get_mut(&id) else {
            return;
        };
        if let Some(at) = search.next() {
            search.running = Some(at);
            let (machine, found, failed_at) = (search.machine, search.found, search.failed_at);
            let family = search.family.clone();
            let check = search.check.clone();
            let kind = self.machines[machine].kind.clone();
            let mut cpu_s = plan::cost(state, &check);
            let mut parallel: f64 = 1.0;
            for product in self.catalog.needs(&family) {
                let behind = parts.builds.behind(product, at, failed_at);
                cpu_s += parts.builds.costs.cost(product, &kind, Some(behind));
                parallel = parallel.max(parts.builds.costs.parallel(product));
            }
            let before_master = found != Found::After;
            let job = Job::Search(id);
            self.command(
                machine,
                Verb::Search,
                Some(family),
                cpu_s,
                parallel,
                before_master,
                state,
                job,
                fx,
            );
            return;
        }
        let Some(search) = self.searches.remove(&id) else {
            return;
        };
        let culprit = search.culprit();
        // The daemon runs the check at the tip once more before it reverts; a defect fails it
        // again, a flake (almost) never does.
        let confirmed = !parts
            .defects
            .failing(state, Subject::Commit(search.failed_at), &search.check)
            .is_empty();
        self.blame(
            now,
            search.machine,
            &search.check,
            &search.family,
            culprit,
            search.found,
            search.in_round,
            confirmed,
            state,
            fx,
        );
        if search.in_round {
            let machine = search.machine;
            if let Some(round) = &mut self.machines[machine].round {
                round.searching = round.searching.saturating_sub(1);
                round.culprits.push(culprit);
            }
            self.advance(now, machine, state, parts, fx);
        }
    }
}
