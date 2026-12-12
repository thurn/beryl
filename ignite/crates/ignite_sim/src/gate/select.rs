//! Choosing a gate's checks: building [`GateInput`] from the landing, the check book and the
//! builds part, applying the scenario's `stage.<family>` rules and calling
//! `ignite_core::gate::plan`.
//!
//! Assumptions:
//!
//! - **Affected checks** come from the builds part's result cache: a family whose inputs the
//!   change's files touch, and each of its checks with the probability the snapshot measured.
//!   The draw is keyed by the ticket (a number with the top bit set, so it never equals a
//!   commit's index), because the change has no commit yet. The same change therefore affects the
//!   same checks at every gate, and a later landing of it affects its commit's checks by the
//!   commit's own draws.
//! - **A check's history** is its record in the check book. A check with no area record has none,
//!   and is charged its family's median cost, as `plan` does for a check that never ran.
//! - **Start-up** is the family's listing command as the gate charges it: the smallest CPU time
//!   of any recorded gate command of the family (`costs.rs`), passed to `plan` as
//!   `family_startup`, so that the budget counts what the run charges. A family with no recorded
//!   gate command has no start-up, as it starts no listing.
//! - **Replacements.** Under the scenario's model, `checks.replace.<family>.cost` scales every
//!   check cost the plan reads for that family: each check's median and the family's median. The
//!   history's model (`Model::History`) leaves them as recorded, since no replacement existed
//!   then. The share is the scenario's estimate; no replacement has been measured.
//! - **Expected failures.** A family's expected failures in the gate are the sum, over its checks
//!   that run, of `ignite_core::score::probability_over_areas` for the change's areas, the chance
//!   `plan` scores the check by.
//! - **No groups, edits or deleted inputs.** The snapshot does not record which checks failed in
//!   exactly the same runs, which checks a change edits, or which inputs it deletes, so none of
//!   those rules applies. A change edits no check's own file, so [`plan`]'s "edited" rule never
//!   fires here.
//! - **Cached checks.** A check is answered from the cache when an earlier gate of the same
//!   ticket and revision passed it on the same base. A check an earlier such gate chose by score
//!   is `paid` for the budget.
//! - **Recent product catches** are the product defects the run detected in the last 14 days
//!   (`ignite_core::score::RECENT_PRODUCT_CATCH_SECONDS`) whose commit shares an area with the
//!   change. Each is one set: its detectors.
//! - **Stages.** `"gate"` marks every affected check of the family always-run; `"tip"`,
//!   `"post"` and `{ every_hours }` hold it (the tip part runs it); `"off"`, a deleted check and a
//!   switched-off check are left out. Whatever the family's manifest says about `always`, the
//!   scenario's rule wins.
//! - **The budget's rate** is the default `land`-class rate (`ClassRates::default`), 17.5 billion
//!   instructions a second, since the snapshot holds no daily rate.
//! - **An open regression** is one in `State::regressions` whose check is the check; the landing
//!   fixes it when the landing ticket is the regression's ticket.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::admission::median;
use ignite_core::budget::{Budget, ClassRates};
use ignite_core::gate::{GateCheck, GateInput, History, Why, plan};
use ignite_core::ids::{CheckName, TicketId as CoreTicket};
use ignite_core::inputs::ChangedPaths;
use ignite_core::score::{
    AreaRecord, BILLIONS_PER_CPU_SECOND, Cost, RECENT_PRODUCT_CATCH_SECONDS, probability_over_areas,
};

use crate::builds::Builds;
use crate::defects::{Defects, Kind, runs};
use crate::events::{CommitId, TicketId};
use crate::scenario::{StagePlace, StageRule};
use crate::state::State;
use crate::time::SimTime;

use super::{Gate, GateRequest};

/// Set in the key of the affected-check draw of a change that has no commit yet.
const CHANGE_KEY: u32 = 1 << 31;

/// One family's checks that a gate runs, with what each costs in billions of instructions.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FamilyRun {
    pub name: String,
    pub checks: Vec<(String, f64)>,
    /// How many of its checks are expected to fail: the sum of their chances.
    pub expected: f64,
    /// The CPU seconds of its check batch when a recorded gate sets them (ratio adjustment);
    /// `None` to cost the batch from `checks`.
    pub cpu_s: Option<f64>,
}

impl FamilyRun {
    pub fn billions(&self) -> f64 {
        self.checks.iter().map(|(_, b)| b).sum()
    }

    /// Billions of instructions per expected failure, the order in which the daemon starts
    /// families (`docs/ignite.md`, "The gate"); infinite for a family expected never to fail.
    pub fn per_failure(&self) -> f64 {
        if self.expected > 0.0 {
            self.billions() / self.expected
        } else {
            f64::INFINITY
        }
    }
}

/// Whose costs a plan is made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Model {
    /// The scenario's, with its `checks.replace` shares.
    Scenario,
    /// History's: the check book's costs as recorded.
    History,
}

/// What [`Gate::select`] decided.
#[derive(Debug)]
pub(super) struct Picked {
    /// The checks to run, by family, in no particular order.
    pub families: Vec<FamilyRun>,
    /// The checks chosen by score, which count against this ticket's budget in a later gate.
    pub scored: BTreeSet<String>,
    /// Families with a check that runs or is answered from the cache.
    pub judged: BTreeSet<String>,
    /// Affected checks the plan leaves to tip verification.
    pub left: Vec<String>,
}

/// The ID `ticket` has in `ignite_core`'s decisions.
pub(super) fn core_ticket(ticket: TicketId) -> CoreTicket {
    CoreTicket::new(format!("S{}", ticket.0)).expect("a letter and digits make a ticket ID")
}

/// The budget the scenario gives a gate.
pub(super) fn budget(state: &State) -> Budget {
    Budget {
        threshold: state.scenario.land.gate_threshold,
        seconds: state.scenario.land.gate_seconds,
        rate: ClassRates::default().land(),
    }
}

impl Gate {
    // One pass over the check book builds every input `plan` reads, so it reads best whole.
    #[allow(clippy::too_many_lines)]
    /// Plans a gate of `req` at the state in force with `budget`, costed by `model`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn select(
        &self,
        req: &GateRequest,
        builds: &Builds,
        defects: &Defects,
        state: &State,
        now: SimTime,
        budget: &Budget,
        model: Model,
    ) -> Picked {
        let changed = ChangedPaths::new(&req.files);
        let key = CHANGE_KEY | req.ticket.0;
        let earned = self
            .earned
            .get(&req.ticket)
            .filter(|e| e.revision == req.revision && e.base == req.base);
        let landing = core_ticket(req.ticket);

        let mut gate_checks = Vec::new();
        let mut chances: BTreeMap<&str, f64> = BTreeMap::new();
        for family in state.checks.family_names() {
            let family = family.as_str();
            let place = match state.scenario.stage.get(family) {
                None => StagePlace::Score,
                Some(StageRule::At(place)) => *place,
                Some(StageRule::Every { .. }) => StagePlace::Tip,
            };
            // A family the change does not touch has no affected check (`affected_by`): it is
            // passed over before its checks are visited, as a snapshot can hold hundreds of
            // thousands.
            if place == StagePlace::Off
                || !builds.cache.inputs().family_touched(family, &changed)
                || carried(req, builds, state, family)
            {
                continue;
            }
            let names: Vec<&str> = state
                .checks
                .family(family)
                .filter(|(name, _)| runs(state, name, family))
                .map(|(name, _)| name.as_str())
                .collect();
            let affected = builds
                .cache
                .affected_by(key, &changed, family, names.iter().copied());
            if affected.is_empty() {
                continue;
            }
            let share = match model {
                Model::Scenario => state.scenario.checks.cost_share(family),
                Model::History => 1.0,
            };
            let (rate, family_median) = family_stats(state, family);
            let startup = self.costs.family(family).min_cpu_s;
            let facts = self.families.get(family);
            for name in names.iter().filter(|n| affected.contains(**n)) {
                let (Some(record), Ok(check)) = (state.checks.get(name), CheckName::new(*name))
                else {
                    continue;
                };
                let areas: Vec<AreaRecord> = req
                    .areas
                    .iter()
                    .map(|a| record.areas.get(a).copied().unwrap_or_default())
                    .collect();
                chances.insert(name, probability_over_areas(&areas, rate));
                gate_checks.push(GateCheck {
                    check,
                    always: match place {
                        StagePlace::Gate => true,
                        StagePlace::Score => facts.is_some_and(|f| f.always),
                        _ => false,
                    },
                    edited: false,
                    inputs_changed: false,
                    digest_changed: false,
                    cached: earned.is_some_and(|e| e.passed.contains(*name)),
                    // Only the change's areas: they are all `plan` reads of a history, and a
                    // gate over thousands of checks should not copy each one's every area.
                    history: (!record.areas.is_empty()).then(|| History {
                        areas: req
                            .areas
                            .iter()
                            .filter_map(|a| Some((a.clone(), *record.areas.get(a)?)))
                            .collect(),
                        median_cost: Cost::Billions(
                            record.cost.billions(BILLIONS_PER_CPU_SECOND) * share,
                        ),
                    }),
                    family_rate: rate,
                    family_median_cost: Cost::Billions(family_median * share),
                    family_startup: Cost::CpuSeconds(startup),
                    needs: facts.map(|f| f.needs.clone()).unwrap_or_default(),
                    group: None,
                    regression: state
                        .regressions
                        .iter()
                        .find(|r| r.check == **name)
                        .map(|r| core_ticket(r.ticket)),
                    held: matches!(place, StagePlace::Tip | StagePlace::Post),
                    last_result: None,
                });
            }
        }

        let unbuilt: BTreeSet<String> = match req.tree.and_then(|t| builds.trees.get(t)) {
            Some(tree) => gate_checks
                .iter()
                .flat_map(|c| c.needs.iter())
                .filter(|p| !tree.built.contains_key(*p))
                .cloned()
                .collect(),
            None => BTreeSet::new(),
        };
        let paid: BTreeSet<CheckName> = earned
            .map(|e| {
                e.scored
                    .iter()
                    .filter_map(|c| CheckName::new(c.as_str()).ok())
                    .collect()
            })
            .unwrap_or_default();
        let recent = recent_catches(defects, state, req, now);
        let no_deleted = BTreeSet::new();
        let input = GateInput {
            areas: &req.areas,
            checks: &gate_checks,
            unbuilt: &unbuilt,
            landing: Some(&landing),
            deleted_inputs: &no_deleted,
            recent_product_catches: &recent,
            paid: &paid,
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        };
        let plan = plan(&input, budget);

        let family_of = |check: &CheckName| {
            state
                .checks
                .get(check.as_str())
                .map_or_else(|| check.family().to_owned(), |r| r.family.clone())
        };
        let mut families: BTreeMap<String, (Vec<(String, f64)>, f64)> = BTreeMap::new();
        let mut judged = BTreeSet::new();
        let mut scored = BTreeSet::new();
        for planned in &plan.run {
            let family = family_of(&planned.check);
            judged.insert(family.clone());
            if planned.why == Why::Scored {
                scored.insert(planned.check.to_string());
            }
            let entry = families.entry(family).or_default();
            entry.0.push((planned.check.to_string(), planned.cost));
            entry.1 += chances.get(planned.check.as_str()).copied().unwrap_or(0.0);
        }
        for planned in &plan.cached {
            judged.insert(family_of(&planned.check));
        }
        let left = plan.left().map(|l| l.check.to_string()).collect();
        Picked {
            families: families
                .into_iter()
                .map(|(name, (checks, expected))| FamilyRun {
                    name,
                    checks,
                    expected,
                    cpu_s: None,
                })
                .collect(),
            scored,
            judged,
            left,
        }
    }
}

/// Whether a strict re-gate carries `family` over from the earlier pass: no commit landed
/// since touches its inputs, and none touches a file of the change.
fn carried(req: &GateRequest, builds: &Builds, state: &State, family: &str) -> bool {
    let Some(carry) = req.carry else {
        return false;
    };
    let Some(tip) = state.tip() else {
        return false;
    };
    let start = carry.base.map_or(0, |b| b.0 + 1);
    (start..=tip.0).all(|c| {
        let overlap = state
            .staging
            .get(c as usize)
            .is_some_and(|commit| commit.files.iter().any(|f| req.files.contains(f)));
        !overlap && !builds.cache.family_touched(CommitId(c), family)
    })
}

/// The share of `family`'s recorded runs that failed, and the median of its checks' costs in
/// billions of instructions.
fn family_stats(state: &State, family: &str) -> (f64, f64) {
    let (mut runs, mut failures) = (0u64, 0u64);
    let mut costs = Vec::new();
    for (_, record) in state.checks.family(family) {
        costs.push(record.cost.billions(BILLIONS_PER_CPU_SECOND));
        for area in record.areas.values() {
            runs += u64::from(area.runs);
            failures += u64::from(area.failures);
        }
    }
    let rate = if runs == 0 {
        0.0
    } else {
        failures as f64 / runs as f64
    };
    (rate, median(&costs).unwrap_or(0.0))
}

/// The product defects detected recently in an area of the change, each as the set of checks
/// that detect it.
fn recent_catches(
    defects: &Defects,
    state: &State,
    req: &GateRequest,
    now: SimTime,
) -> Vec<BTreeSet<CheckName>> {
    let window_ms = (RECENT_PRODUCT_CATCH_SECONDS * 1000.0) as u64;
    defects
        .all()
        .iter()
        .filter(|d| d.kind == Kind::Product)
        .filter(|d| d.detected.is_some_and(|(at, _)| at.0 + window_ms >= now.0))
        .filter(|d| {
            d.commit
                .and_then(|c| state.staging.get(c.0 as usize))
                .is_some_and(|c| c.areas.iter().any(|a| req.areas.contains(a)))
        })
        .map(|d| {
            d.detectors
                .keys()
                .filter_map(|c| CheckName::new(c.as_str()).ok())
                .collect::<BTreeSet<_>>()
        })
        .filter(|set| !set.is_empty())
        .collect()
}
