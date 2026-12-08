//! Which checks a tip phase runs and how their verdicts are recorded.

use std::collections::HashMap;

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{CachedResult, ResultKey};

use super::verify::count;
use super::{TipCheck, TipRun, TipVerifier, meter, settle_runs, verdict};
use crate::server::Context;

/// The checks of one phase that need a run, separating those that must ignore the cache.
#[derive(Default)]
pub(super) struct RunPlan<'a> {
    pub queued: Vec<&'a TipCheck>,
    pub recheck: Vec<&'a TipCheck>,
}

impl TipVerifier {
    pub(super) fn plan_runs<'a>(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        checks: impl Iterator<Item = (&'a TipCheck, Option<CachedResult>)>,
        verdicts: &mut HashMap<ResultKey, TipRun>,
    ) -> RunPlan<'a> {
        let now = ctx.clock.now();
        let mut plan = RunPlan::default();
        let mut planned = Vec::new();
        for (check, hit) in checks {
            planned.push(check);
            let held = self
                .held_off
                .get(&check.key)
                .is_some_and(|until| now < *until);
            match hit.filter(|_| check.reuse) {
                // A failure is run again once here before it holds `master`, whoever stored it:
                // another machine's may be a fault of that machine, this one's a fault of one
                // run. The rerun's result is stored over it, and stands afterwards.
                Some(hit)
                    if hit.outcome == Outcome::Fail
                        && check.runnable
                        && !held
                        && (hit.machine != ctx.machine
                            || self.rechecked.insert(check.key.clone())) =>
                {
                    plan.recheck.push(check);
                }
                Some(hit) => {
                    verdicts.insert(check.key.clone(), verdict(check, hit.outcome, hit.output));
                }
                None if held => {}
                None if check.runnable && check.reuse => plan.queued.push(check),
                None if check.runnable => plan.recheck.push(check),
                None => {}
            }
        }
        self.record_cached(ctx, tip, planned, &plan.queued, &plan.recheck);
        plan
    }

    pub(super) fn run_rechecks(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        checks: &[TipCheck],
        recheck: &[&TipCheck],
        verdicts: &mut HashMap<ResultKey, TipRun>,
        tally: &mut meter::Tally,
    ) {
        if !recheck.is_empty() {
            let names: Vec<CheckName> = recheck.iter().map(|check| check.check.clone()).collect();
            // Cached failures are run again before `master` moves.
            let runs = self.work.run(ctx, tip, &names, true, true);
            self.record_runs(checks, runs, verdicts, tally);
        }
    }

    pub(super) fn record_runs(
        &mut self,
        checks: &[TipCheck],
        runs: Vec<TipRun>,
        verdicts: &mut HashMap<ResultKey, TipRun>,
        tally: &mut meter::Tally,
    ) {
        tally.ran = tally.ran.saturating_add(count(runs.len()));
        settle_runs(checks, runs, verdicts, &mut self.own_outputs);
    }
}
