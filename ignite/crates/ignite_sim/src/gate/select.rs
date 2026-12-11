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
//! - **Start-up** is zero for every family: the snapshot cannot separate it from a check's cost
//!   (see `costs.rs`), so the plan's budget counts checks only.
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
use ignite_core::score::{BILLIONS_PER_CPU_SECOND, Cost, RECENT_PRODUCT_CATCH_SECONDS};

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
}

impl FamilyRun {
    pub fn billions(&self) -> f64 {
        self.checks.iter().map(|(_, b)| b).sum()
    }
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
    /// Plans a gate of `req` at the state in force with `budget`.
    pub(super) fn select(
        &self,
        req: &GateRequest,
        builds: &Builds,
        defects: &Defects,
        state: &State,
        now: SimTime,
        budget: &Budget,
    ) -> Picked {
        let changed = ChangedPaths::new(&req.files);
        let key = CHANGE_KEY | req.ticket.0;
        let earned = self
            .earned
            .get(&req.ticket)
            .filter(|e| e.revision == req.revision && e.base == req.base);
        let landing = core_ticket(req.ticket);

        let mut by_family: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, record) in state.checks.iter() {
            if runs(state, name, &record.family) {
                by_family.entry(&record.family).or_default().push(name);
            }
        }
        let mut gate_checks = Vec::new();
        for (family, names) in &by_family {
            let place = match state.scenario.stage.get(*family) {
                None => StagePlace::Score,
                Some(StageRule::At(place)) => *place,
                Some(StageRule::Every { .. }) => StagePlace::Tip,
            };
            if place == StagePlace::Off || carried(req, builds, state, family) {
                continue;
            }
            let affected = builds
                .cache
                .affected_by(key, &changed, family, names.iter().copied());
            if affected.is_empty() {
                continue;
            }
            let (rate, family_median) = family_stats(state, family);
            let facts = self.families.get(*family);
            for name in names.iter().filter(|n| affected.contains(**n)) {
                let (Some(record), Ok(check)) = (state.checks.get(name), CheckName::new(*name))
                else {
                    continue;
                };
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
                    history: (!record.areas.is_empty()).then(|| History {
                        areas: record.areas.clone(),
                        median_cost: record.cost,
                    }),
                    family_rate: rate,
                    family_median_cost: Cost::Billions(family_median),
                    family_startup: Cost::Billions(0.0),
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
        let mut families: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
        let mut judged = BTreeSet::new();
        let mut scored = BTreeSet::new();
        for planned in &plan.run {
            let family = family_of(&planned.check);
            judged.insert(family.clone());
            if planned.why == Why::Scored {
                scored.insert(planned.check.to_string());
            }
            families
                .entry(family)
                .or_default()
                .push((planned.check.to_string(), planned.cost));
        }
        for planned in &plan.cached {
            judged.insert(family_of(&planned.check));
        }
        let left = plan.left().map(|l| l.check.to_string()).collect();
        Picked {
            families: families
                .into_iter()
                .map(|(name, checks)| FamilyRun { name, checks })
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
