//! Landing a gated change onto `staging`: by verdict, strictly, or as an express landing
//! (`docs/ignite.md`, "Landing by verdict", "Strict mode" and "Express landings").
//!
//! Assumptions:
//!
//! - **Verdict mode** lands a passed change by rebase when no commit landed since the gate's base.
//!   When some did, it runs the rechecks the documentation names and nothing else:
//!   - with `land.recheck_builds`, every check the gate ran in a family declared `builds = true`
//!     (the manifest's flag; the documentation says "every family declared `builds = true` that
//!     the gate judged", and the gate runs a judged family's chosen checks, not its whole list);
//!   - with an overlap (a commit since the base changed a file the ticket also changed), each
//!     check `land.recheck_on_overlap` names that the check book knows and has on.
//!
//!   The rechecks judge the change on the tip, with the same failure rule as a gate (a check
//!   whose defects are all on the tip already is the tip's failure, not the change's). A failure
//!   refuses the landing, and [`Gate::outcome`] then holds the recheck's failures; the agents
//!   part gates again. A landing with no recheck to run pushes at once, as a replayed landing.
//! - **Strict mode** lands only when `staging`'s tip is the gate's base, and returns
//!   [`LandStep::Stale`] when a landing came in between, so that the agents part gates again on
//!   the new tip with [`GateRequest::carry`] set, which carries over the families that nothing
//!   landed since touched.
//! - **An express landing** pushes at once whatever the tip is, since it has no gate to be stale.
//! - **A landing during the landings freeze** is refused unless the ticket may land
//!   (`State::landing_allowed`). The freeze is tested when the landing starts and again when its
//!   rechecks pass, as `ignite land` tests the emergency in force before it pushes: rechecks run
//!   for minutes, and a freeze that begins meanwhile holds the push. A held landing keeps its
//!   gate's verdict (the recheck's outcome is not stored, [`Gate::take_held`] says it was held),
//!   so the next `land` after the freeze rechecks from that verdict's base over everything that
//!   landed since.
//! - **No interaction defects.** The defects part gives each defect to one ticket (or to
//!   `staging` from history), and a check fails on a tree when that tree holds one of its
//!   defects. No defect needs two changes together to break a check, so a recheck, which judges
//!   the change on the tip, fails only on the ticket's own defects or by flake, never on the
//!   combination with what landed since its base. The documentation's reason for
//!   `recheck_builds` (a landing that added a function argument, replayed over a commit adding a
//!   call with the old arguments) is such an interaction. The simulator therefore counts the
//!   cost of rechecks but understates what they catch, and the breakages they would have
//!   prevented never reach the tip in a run either. The snapshot cannot supply a rate for them:
//!   it records a failed recheck, not whether the change failed alone.
//! - **Recheck costs.** A recheck of a check the gate ran costs what it cost there; a check of
//!   `recheck_on_overlap` costs its check-book median times its family's
//!   `checks.replace.<family>.cost` share. Rechecks are not scored, so their families run in
//!   name order.

use std::collections::{BTreeMap, BTreeSet};

use crate::events::Stage;
use crate::scenario::LandMode;
use crate::state::State;
use crate::time::SimTime;

use super::select::FamilyRun;
use super::{Ctx, Gate, GateOutcome, GateRequest};

use ignite_core::score::BILLIONS_PER_CPU_SECOND;

/// What [`Gate::land`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandStep {
    /// The commit is on `staging`.
    Landed(crate::events::CommitId),
    /// Rechecks are running; the session is woken when they end, and [`Gate::landed`] says
    /// whether the commit went in.
    Rechecking,
    /// Strict mode: a landing came in since the gate. Gate again on the tip.
    Stale,
    /// The landings freeze holds this ticket.
    Frozen,
    /// The ticket has no passed gate.
    NoVerdict,
}

impl Gate {
    /// Lands the change `req` whose gate passed.
    pub fn land(
        &mut self,
        now: SimTime,
        req: &GateRequest,
        ctx: &mut Ctx<'_>,
        state: &mut State,
        fx: &mut crate::events::Effects,
    ) -> LandStep {
        self.flush(ctx);
        ctx.builds.sync(&state.staging);
        if !state.landing_allowed(req.ticket) {
            return LandStep::Frozen;
        }
        let Some(verdict) = self
            .outcomes
            .get(&req.ticket)
            .filter(|o| o.done && o.passed && !o.recheck)
            .cloned()
        else {
            return LandStep::NoVerdict;
        };
        let tip = state.tip();
        if verdict.express {
            return LandStep::Landed(self.push(now, req, &verdict, false, state, fx));
        }
        if tip == verdict.base {
            return LandStep::Landed(self.push(now, req, &verdict, false, state, fx));
        }
        if state.scenario.land.mode == LandMode::Strict {
            return LandStep::Stale;
        }
        let families = self.rechecks(req, &verdict, state);
        if families.is_empty() {
            return LandStep::Landed(self.push(now, req, &verdict, true, state, fx));
        }
        let mut outcome = GateOutcome {
            base: tip,
            recheck: true,
            judged: verdict.judged.clone(),
            ..GateOutcome::default()
        };
        let (first, later) = self.judge(
            now,
            req,
            Stage::Recheck,
            tip,
            families,
            ctx,
            state,
            fx,
            &mut outcome,
        );
        self.start(
            now,
            req.clone(),
            outcome,
            first,
            later,
            Some(true),
            BTreeSet::default(),
            state,
            fx,
        );
        LandStep::Rechecking
    }

    /// The checks a verdict landing over later commits runs again, by family.
    fn rechecks(&self, req: &GateRequest, verdict: &GateOutcome, state: &State) -> Vec<FamilyRun> {
        let start = verdict.base.map_or(0, |b| b.0 as usize + 1);
        let overlap = state
            .staging
            .get(start..)
            .unwrap_or_default()
            .iter()
            .any(|c| c.files.iter().any(|f| req.files.contains(f)));
        let mut by_family: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
        let mut add = |check: &str, billions: f64| {
            if let Some(record) = state.checks.get(check) {
                by_family
                    .entry(record.family.clone())
                    .or_default()
                    .insert(check.to_owned(), billions);
            }
        };
        if state.scenario.land.recheck_builds {
            for (check, billions) in &verdict.ran {
                let builds = state
                    .checks
                    .get(check)
                    .and_then(|r| self.families.get(&r.family))
                    .is_some_and(|f| f.builds);
                if builds {
                    add(check, *billions);
                }
            }
        }
        if overlap {
            for check in &state.scenario.land.recheck_on_overlap {
                if let Some(record) = state.checks.get(check).filter(|r| r.on) {
                    let share = state.scenario.checks.cost_share(&record.family);
                    add(check, record.cost.billions(BILLIONS_PER_CPU_SECOND) * share);
                }
            }
        }
        by_family
            .into_iter()
            .map(|(name, checks)| FamilyRun {
                name,
                checks: checks.into_iter().collect(),
                // Rechecks are not scored, so all share one order: by family name.
                expected: 0.0,
                cpu_s: None,
            })
            .collect()
    }
}
