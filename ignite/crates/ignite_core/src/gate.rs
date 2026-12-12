//! Gate selection: which checks run before a landing and which are left to tip verification.
//!
//! [`plan`] is a pure function from what a change touches and what the hub knows of each check
//! it affects to a [`GatePlan`]. See "Where regression checks run" in `docs/ignite.md`.
//!
//! - The always set (checks in a family marked `always = true`) is looked up or run on every
//!   landing, outside the threshold and the budget.
//! - A check whose own file the change edits, or whose input was deleted, runs outside the
//!   budget. So does a check of a family that sets `own_inputs_run_in_gate` when the change
//!   adds, edits or deletes one of the inputs its list line names for itself
//!   ([`GateCheck::inputs_changed`]). Its record says nothing about such a change: a random
//!   scenario that draws a card the change adds plays a new position, and its clean record was
//!   earned on other positions. So does one check of each close that recently recorded a product bug caught in one
//!   of the change's areas: every check of a close failed on the same first bad commit, so one
//!   of them catches that defect again. The one is a member that already runs for another
//!   reason when there is one, else a cached member, else the cheapest. The close's other checks
//!   are scored like any other. The catches that run spend at most one budget between them,
//!   cheapest first ([`within_one_budget`]); a catch past it is scored like any other check.
//! - A check with an open regression ticket is left out and reported as known to fail, unless
//!   the ticket being landed is that regression's, in which case it must run, outside the
//!   budget. This holds in the always set and for deleted inputs too, unless the change edits
//!   the check's own file. The landing passes a check it found failing at the tip it was rebased
//!   onto here as one with an open regression ticket.
//! - A check that needs a build product the tree has never built is left to tip verification
//!   unless it must run anyway: the gate runs checks on what the tree has already compiled, and
//!   a cold build belongs to the tip. An incremental rebuild of a product the tree has built
//!   before is simply done. Builds are outside the budget either way. A product a check that
//!   must run needs is built for it, so it is not cold for the scored checks.
//! - Every other check is chosen greedily by [`crate::score`]: the highest score first, until the
//!   best score left is below the threshold or the next check would take the spending past the
//!   budget ([`Budget`]).
//! - Checks in one group (checks that failed in exactly the same runs) are scored as one check
//!   with their summed cost, and are chosen or left together.
//!   A member that must run anyway leaves its group first.
//! - A chosen check whose result is cached is answered from the cache and costs nothing against
//!   the budget, unless an earlier gate of the same change chose it by score
//!   ([`GateInput::paid`]). That gate already spent the change's budget on it, so the check
//!   counts against this gate's budget as well, with its family's start-up, and a second gate
//!   of an unchanged change (`ignite check` and then `ignite land`) chooses the same checks
//!   instead of spending a second budget on checks with lower scores.
//!   A check with a deleted input runs again because the missing path may be absent from its
//!   input hash.
//! - A check's cost leaves out the start-up of the command it runs in, which its family pays
//!   once ([`GateCheck::family_startup`]): with the first check of the family that must run, or
//!   else with the first one chosen by score, when it counts against the budget. A score
//!   divides by the check's own cost alone, so a family's first check is not passed over for the
//!   start-up the checks after it share.
//!
//! - A check whose family's `stage` keeps it out of this plan ([`GateCheck::held`]) is never
//!   chosen by score, nor as a recent product catch, and is left to the next stage
//!   ([`GatePlan::held`]). Whatever forces a check still runs it.
//!
//! Tip verification splits a round's checks with the same function, with a threshold of zero
//! and its own budget.

use std::collections::{BTreeMap, BTreeSet};

use crate::budget::Budget;
use crate::ids::{CheckName, TicketId};
use crate::score::{AreaRecord, Cost, per_cost, probability_over_areas};

/// What the hub knows of one check the change affects.
// Each flag is a separate fact about the check or the change; no two of them form a state.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq)]
pub struct GateCheck {
    pub check: CheckName,
    /// In a family marked `always = true`.
    pub always: bool,
    /// The change edits the check's own file.
    pub edited: bool,
    /// The check's family sets `own_inputs_run_in_gate`, and the change adds, edits or deletes
    /// one of the inputs the check's list line names for itself.
    pub inputs_changed: bool,
    /// The check's family sets `digest_changes_run_in_gate`, and the check's `digest` differs
    /// from the base commit's listing.
    pub digest_changed: bool,
    /// The result cache holds this check's outcome for the tree's input hash.
    pub cached: bool,
    /// The check's runs, or `None` for a check that has never run.
    pub history: Option<History>,
    /// The family's share of runs that failed.
    pub family_rate: f64,
    /// The family's median cost, which a check that has never run is charged.
    pub family_median_cost: Cost,
    /// What starting one of the family's commands costs, paid once for the family however many
    /// of its checks run; zero while unknown.
    pub family_startup: Cost,
    /// Build products that must be current before the check runs.
    pub needs: Vec<String>,
    /// Checks that failed in exactly the same runs share a group.
    pub group: Option<String>,
    /// The open regression ticket for this check, if one is open.
    pub regression: Option<TicketId>,
    /// Its family's `stage` keeps it from being chosen by score in this plan: in the landing gate
    /// for a family with `stage = "tip"` or `"after-master"`, and before `master` moves for one
    /// with `"after-master"`. Only a reason that forces it runs it here.
    pub held: bool,
    /// When the check's newest result at any input hash was stored, on the platform being
    /// scored; `None` when unknown. Only tip verification reads it, to run a check that has gone
    /// unrun for [`crate::tipround::STALE_S`] before `master` moves. The landing gate ignores it.
    pub last_result: Option<crate::time::Timestamp>,
}

/// One check's record.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    /// Runs and failures after changes to each area.
    pub areas: BTreeMap<String, AreaRecord>,
    /// The median cost of its last 20 runs.
    pub median_cost: Cost,
}

/// Everything [`plan`] reads.
#[derive(Clone, Copy, Debug)]
pub struct GateInput<'a> {
    /// The areas the change touches: workspace packages, and second-level directories outside the
    /// workspaces.
    pub areas: &'a [String],
    pub checks: &'a [GateCheck],
    /// Build products the tree has never built. A check that needs one is left to tip
    /// verification unless it must run.
    pub unbuilt: &'a BTreeSet<String>,
    /// The ticket being landed.
    pub landing: Option<&'a TicketId>,
    /// Checks with a declared or recorded input deleted by this change.
    pub deleted_inputs: &'a BTreeSet<CheckName>,
    /// The recent product catches in an area this change touches, one set of checks for each
    /// regression close that recorded them. One check of each set must run.
    pub recent_product_catches: &'a [BTreeSet<CheckName>],
    /// The checks an earlier gate of the same change chose by score. The budget belongs
    /// to the change, not to each gate: such a check, when cached, still counts against it.
    pub paid: &'a BTreeSet<CheckName>,
    /// The rate at which a cost known only in CPU seconds converts to billions of instructions
    /// ([`crate::score::BILLIONS_PER_CPU_SECOND`]).
    pub billions_per_cpu_second: f64,
}

/// Why a check is in the gate.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// In the always set.
    Always,
    /// The change edits it.
    Edited,
    /// The change deletes an input it reads.
    DeletedInput,
    /// The change touches one of its own inputs, and its family runs such a check in the gate.
    InputsChanged,
    /// Its digest changed relative to the base commit, and its family runs such a check in the
    /// gate.
    DigestChanged,
    /// The ticket being landed is this check's regression ticket.
    Fixes,
    /// The check recently caught a product bug in an area this change touches.
    RecentProductCatch,
    /// Its score is at or above the threshold and it fit within the budget.
    Scored,
}

/// A check the gate runs or answers from the cache.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub check: CheckName,
    pub why: Why,
    /// The score when it was chosen; `None` for the always set.
    pub score: Option<f64>,
    /// What one run of it costs, in billions of instructions; for a cached check, what the
    /// cache saved.
    pub cost: f64,
}

/// An affected check the gate does not run, with its score when the selection stopped.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub check: CheckName,
    pub score: f64,
    /// What one run of it costs, in billions of instructions.
    pub cost: f64,
}

/// Where each affected check is answered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GatePlan {
    /// Checks to run, in order: the always set, then the checks that must run, then the scored
    /// checks in the order they were chosen.
    pub run: Vec<Planned>,
    /// Chosen checks whose outcome comes from the result cache, in the same order.
    pub cached: Vec<Planned>,
    /// Checks at or above the threshold that the budget left to tip verification, by score.
    pub past_budget: Vec<Left>,
    /// Checks at or above the threshold that need a product the tree has never built, left to
    /// tip verification, by score.
    pub cold: Vec<Left>,
    /// Checks below the threshold, left to tip verification, by score.
    pub tip: Vec<Left>,
    /// Checks that nothing forced and that their family's `stage` keeps out of this plan, left
    /// to the next stage, by score.
    pub held: Vec<Left>,
    /// Checks left out because a regression ticket for them is open, with that ticket.
    pub known_failing: Vec<(CheckName, TicketId)>,
    /// Billions of instructions the scored checks spend, with the start-ups of the families
    /// they start: what counts against the budget.
    pub scored_cost: f64,
    /// Billions of instructions the always set and the other checks that must run spend, with
    /// the start-ups of their families.
    pub forced_cost: f64,
    /// Billions of the budget that an earlier gate of the same change spent on checks
    /// chosen by score that this gate answers from the cache, with their families' start-ups
    /// ([`GateInput::paid`]).
    pub paid_cost: f64,
}

impl GatePlan {
    /// Every check the plan leaves to a later stage.
    pub fn left(&self) -> impl Iterator<Item = &Left> {
        self.past_budget
            .iter()
            .chain(&self.cold)
            .chain(&self.tip)
            .chain(&self.held)
    }

    /// The checks a tip round's split runs after `master` moves.
    pub fn after_master(&self) -> impl Iterator<Item = &Left> {
        self.past_budget.iter().chain(&self.tip).chain(&self.held)
    }
}

/// The summed cost of `left`, in billions of instructions.
pub fn cost_of(left: &[Left]) -> f64 {
    left.iter().map(|left| left.cost).sum()
}

/// One check, or one group of checks, as the greedy selection sees it.
struct Unit<'a> {
    /// Sorted by name.
    members: Vec<&'a GateCheck>,
    probability: f64,
    /// The members' summed cost, cached members included: the score's denominator.
    cost: f64,
    /// The summed cost of the members that would run.
    run_cost: f64,
    /// The builds the members that would run need.
    needs: BTreeSet<&'a str>,
}

impl Unit<'_> {
    fn score(&self) -> f64 {
        per_cost(self.probability, self.cost)
    }

    fn name(&self) -> &CheckName {
        &self.members[0].check
    }

    /// A member that would run needs a product the tree has never built.
    fn cold(&self, unbuilt: &BTreeSet<String>) -> bool {
        self.needs.iter().any(|need| unbuilt.contains(*need))
    }
}

/// Decides where each affected check runs. The same input gives the same plan, whatever the
/// order of `input.checks`.
pub fn plan(input: &GateInput<'_>, budget: &Budget) -> GatePlan {
    let mut checks: Vec<&GateCheck> = input.checks.iter().collect();
    checks.sort_by(|a, b| a.check.cmp(&b.check));

    let mut plan = GatePlan::default();
    let mut scored: Vec<&GateCheck> = Vec::new();
    let mut must_run: Vec<(&GateCheck, Why)> = Vec::new();
    let mut always: Vec<&GateCheck> = Vec::new();
    // Checks of a recent close that nothing else forces: one per close runs, the rest are scored.
    let mut recent: Vec<&GateCheck> = Vec::new();
    let mut held: Vec<&GateCheck> = Vec::new();
    for check in checks {
        // A check that already fails at the tip is known to fail even in the always set: the
        // set exists so that no landing produces a tip that fails it, and this tip already does.
        let known = check
            .regression
            .as_ref()
            .is_some_and(|ticket| input.landing != Some(ticket));
        if input.deleted_inputs.contains(&check.check) && !known {
            must_run.push((check, Why::DeletedInput));
        } else if check.always && !known {
            always.push(check);
        } else if check.edited {
            must_run.push((check, Why::Edited));
        } else if check.inputs_changed && check.regression.is_none() {
            must_run.push((check, Why::InputsChanged));
        } else if check.digest_changed && !known {
            must_run.push((check, Why::DigestChanged));
        } else if let Some(ticket) = &check.regression {
            if input.landing == Some(ticket) {
                must_run.push((check, Why::Fixes));
            } else {
                plan.known_failing
                    .push((check.check.clone(), ticket.clone()));
            }
        } else if check.held {
            held.push(check);
        } else if input
            .recent_product_catches
            .iter()
            .any(|close| close.contains(&check.check))
        {
            recent.push(check);
        } else {
            scored.push(check);
        }
    }
    let chosen = within_one_budget(
        input,
        budget,
        &one_per_close(input, &always, &must_run, &recent),
        &recent,
    );
    for check in recent {
        if chosen.contains(&check.check) {
            must_run.push((check, Why::RecentProductCatch));
        } else {
            scored.push(check);
        }
    }

    let forced: Vec<(&GateCheck, Why)> = always
        .into_iter()
        .map(|check| (check, Why::Always))
        .chain(must_run)
        .collect();
    // A product that a check which must run needs is built for it, so it is no longer cold for
    // the checks chosen by score.
    let mut unbuilt = input.unbuilt.clone();
    for (check, _) in forced
        .iter()
        .filter(|(check, why)| !check.cached || *why == Why::DeletedInput)
    {
        for need in &check.needs {
            unbuilt.remove(need);
        }
    }
    // The families whose start-up a check that runs has paid.
    let mut started: BTreeSet<&str> = BTreeSet::new();
    for (check, why) in forced {
        let score = (why != Why::Always).then(|| unit(input, vec![check]).score());
        let use_cached = check.cached && why != Why::DeletedInput;
        let planned = Planned {
            check: check.check.clone(),
            why,
            score,
            cost: cost(input, check),
        };
        if use_cached {
            plan.cached.push(planned);
            continue;
        }
        plan.forced_cost += planned.cost + startups(input, [check], &mut started);
        plan.run.push(planned);
    }

    choose(
        input,
        budget,
        &unbuilt,
        units(input, scored),
        &mut started,
        &mut plan,
    );
    plan.held = left_held(input, held);
    plan
}

/// The checks their family's `stage` holds out of this plan, by score.
fn left_held(input: &GateInput<'_>, held: Vec<&GateCheck>) -> Vec<Left> {
    let mut left: Vec<Left> = held
        .into_iter()
        .map(|check| Left {
            check: check.check.clone(),
            score: unit(input, vec![check]).score(),
            cost: cost(input, check),
        })
        .collect();
    left.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.check.cmp(&b.check))
    });
    left
}

/// The checks of `recent` that must run so that each recent close in
/// [`GateInput::recent_product_catches`] has one check in the gate. A close with a member in
/// `always` or `must_run` needs none. Otherwise the close's member in `recent` that another
/// close already chose runs, else a cached one, since it costs nothing, else its cheapest, by
/// name among equals. A close none of whose
/// checks this change lists needs none.
///
/// Before 2026-12-03 every check of a close ran. Closes that record a fix stamp each check filed
/// on the ticket, and an interface regression is filed for each phone layout it breaks, so one
/// close of a toolkit fix stamped 46 interface checks, and every later change to the client ran
/// all of them, outside the budget, for 14 days. On 2026-12-03 a one-line change to `game_hud`
/// ran 59 such checks from 24 closes.
fn one_per_close(
    input: &GateInput<'_>,
    always: &[&GateCheck],
    must_run: &[(&GateCheck, Why)],
    recent: &[&GateCheck],
) -> BTreeSet<CheckName> {
    let forced: BTreeSet<&CheckName> = always
        .iter()
        .map(|check| &check.check)
        .chain(must_run.iter().map(|(check, _)| &check.check))
        .collect();
    let mut chosen = BTreeSet::new();
    for close in input.recent_product_catches {
        if close.iter().any(|check| forced.contains(check)) {
            continue;
        }
        let best = recent
            .iter()
            .filter(|check| close.contains(&check.check))
            .min_by(|a, b| {
                let again = |check: &GateCheck| chosen.contains(&check.check);
                again(b)
                    .cmp(&again(a))
                    .then(b.cached.cmp(&a.cached))
                    .then(cost(input, a).total_cmp(&cost(input, b)))
                    .then(a.check.cmp(&b.check))
            });
        if let Some(best) = best {
            chosen.insert(best.check.clone());
        }
    }
    chosen
}

/// The checks of `chosen` (from [`one_per_close`]) that run as recent product catches: the
/// cached ones, which cost nothing, and the others cheapest first, by name among equals, while
/// their summed cost stays within `budget`. The rest are scored like any other check, and tip
/// verification runs whatever the gate leaves.
///
/// Until 2026-12-12 every chosen catch ran, however costly. The catalog-wide tests of
/// `vellum_cards` (every card's mutants killed, every ability exercised by a scenario) each
/// recorded product catches every few days, so a change to any card ran four of them, about
/// 2,000 billion instructions against a budget of about 970 billion. From 2026-12-10 to
/// 2026-12-12 they were 97% of the CPU that `rust` checks spent in gates.
fn within_one_budget(
    input: &GateInput<'_>,
    budget: &Budget,
    chosen: &BTreeSet<CheckName>,
    recent: &[&GateCheck],
) -> BTreeSet<CheckName> {
    let mut paying: Vec<(&GateCheck, f64)> = recent
        .iter()
        .filter(|check| chosen.contains(&check.check) && !check.cached)
        .map(|check| (*check, cost(input, check)))
        .collect();
    paying.sort_by(|(a, a_cost), (b, b_cost)| {
        a_cost.total_cmp(b_cost).then_with(|| a.check.cmp(&b.check))
    });
    let mut left = budget.billions();
    let mut kept: BTreeSet<CheckName> = recent
        .iter()
        .filter(|check| chosen.contains(&check.check) && check.cached)
        .map(|check| check.check.clone())
        .collect();
    for (check, cost) in paying {
        if cost > left {
            break;
        }
        left -= cost;
        kept.insert(check.check.clone());
    }
    kept
}

/// The start-ups of the families of `checks` that are not in `started` yet, in billions of
/// instructions, adding those families to it.
fn startups<'a>(
    input: &GateInput<'_>,
    checks: impl IntoIterator<Item = &'a GateCheck>,
    started: &mut BTreeSet<&'a str>,
) -> f64 {
    checks
        .into_iter()
        .filter(|check| started.insert(check.check.family()))
        .map(|check| check.family_startup.billions(input.billions_per_cpu_second))
        .sum()
}

/// What `startups` would add for the members of `unit` that run, without paying them.
///
/// It sums the same members in the same order as `startups`, but keeps only the families new
/// to `started` instead of cloning it: `choose` calls this for every unit left on each pass once
/// the budget is spent, and a clone of `started` there made a gate of a few thousand checks
/// quadratic in time.
fn unpaid(input: &GateInput<'_>, unit: &Unit<'_>, started: &BTreeSet<&str>) -> f64 {
    let mut new: BTreeSet<&str> = BTreeSet::new();
    unit.members
        .iter()
        .filter(|m| !m.cached)
        .filter(|m| {
            let family = m.check.family();
            !started.contains(family) && new.insert(family)
        })
        .map(|m| m.family_startup.billions(input.billions_per_cpu_second))
        .sum()
}

/// Chooses among `units` greedily by score until the best score left is below the threshold or
/// the next unit would take the spending past the budget, then leaves the rest to the tip.
fn choose<'a>(
    input: &GateInput<'a>,
    budget: &Budget,
    unbuilt: &BTreeSet<String>,
    units: Vec<Unit<'a>>,
    started: &mut BTreeSet<&'a str>,
    plan: &mut GatePlan,
) {
    let limit = budget.billions();
    let (cold, mut units): (Vec<Unit<'a>>, Vec<Unit<'a>>) =
        units.into_iter().partition(|unit| unit.cold(unbuilt));
    // Once the budget would be passed, only units that cost nothing remain eligible: a unit whose
    // members are all cached spends no instructions, so the budget has no reason to leave it out.
    // A unit that would start a family costs its start-up.
    let mut spent_out = false;
    // The families whose start-up an earlier gate of the change paid for a check it chose.
    let mut paid_started: BTreeSet<&str> = BTreeSet::new();
    // A unit's score does not change while choosing, so the units are sorted once, best first
    // (highest score, then the smallest name), and scanned in that order: the first eligible
    // unit in the scan is the best eligible one. Searching for the best afresh after every pick
    // made a gate of a few thousand checks quadratic in time.
    units.sort_by(|a, b| {
        b.score()
            .total_cmp(&a.score())
            .then_with(|| a.name().cmp(b.name()))
    });
    let mut taken = vec![false; units.len()];
    let mut index = 0;
    while index < units.len() {
        let unit = &units[index];
        if taken[index] || (spent_out && unit.run_cost + unpaid(input, unit, started) > 0.0) {
            index += 1;
            continue;
        }
        let score = unit.score();
        if score < budget.threshold {
            break;
        }
        // A unit that adds nothing always fits. Charges for checks an earlier gate chose
        // (`paid_cost`) are never refused, so they can take the spending past the limit; a free
        // unit refused then would stay eligible and be chosen again forever. With this, each
        // unit is taken, stops the choice, or sets `spent_out` once.
        let adds = unit.run_cost + unpaid(input, unit, started);
        if adds > 0.0 && plan.scored_cost + plan.paid_cost + adds > limit {
            // Every unit before this one is taken, and this one is no longer eligible.
            spent_out = true;
            index += 1;
            continue;
        }
        taken[index] = true;
        let families = started.len();
        let running = unit.members.iter().copied().filter(|m| !m.cached);
        plan.scored_cost += unit.run_cost + startups(input, running, started);
        plan.paid_cost += paid_charge(input, unit, started, &mut paid_started);
        for member in &unit.members {
            let planned = Planned {
                check: member.check.clone(),
                why: Why::Scored,
                score: Some(score),
                cost: cost(input, member),
            };
            if member.cached {
                plan.cached.push(planned);
            } else {
                plan.run.push(planned);
            }
        }
        // Once spent out, a unit passed over earlier may cost nothing now that this one started
        // a family (one whose start-up is free), so the scan begins again from the best.
        index = if spent_out && started.len() > families {
            0
        } else {
            index + 1
        };
    }
    let units: Vec<Unit<'a>> = units
        .into_iter()
        .zip(taken)
        .filter_map(|(unit, taken)| (!taken).then_some(unit))
        .collect();

    let mut left: Vec<(bool, f64, &Unit<'_>)> = units
        .iter()
        .map(|unit| (false, unit.score(), unit))
        .chain(cold.iter().map(|unit| (true, unit.score(), unit)))
        .collect();
    left.sort_by(|(_, a_score, a), (_, b_score, b)| {
        b_score
            .total_cmp(a_score)
            .then_with(|| a.name().cmp(b.name()))
    });
    for (cold, score, unit) in left {
        let target = if score < budget.threshold {
            &mut plan.tip
        } else if cold {
            &mut plan.cold
        } else {
            &mut plan.past_budget
        };
        target.extend(unit.members.iter().map(|member| Left {
            check: member.check.clone(),
            score,
            cost: cost(input, member),
        }));
    }
}

/// What the cached members of `unit` that an earlier gate of the change chose by score charge
/// the budget: their costs, and the start-up of each of their families that neither a check
/// this gate runs nor an earlier such charge has paid, adding those families to `paid_started`.
fn paid_charge<'a>(
    input: &GateInput<'a>,
    unit: &Unit<'a>,
    started: &BTreeSet<&'a str>,
    paid_started: &mut BTreeSet<&'a str>,
) -> f64 {
    unit.members
        .iter()
        .copied()
        .filter(|member| member.cached && input.paid.contains(&member.check))
        .map(|member| {
            let family = member.check.family();
            let startup = if started.contains(family) || !paid_started.insert(family) {
                0.0
            } else {
                member
                    .family_startup
                    .billions(input.billions_per_cpu_second)
            };
            cost(input, member) + startup
        })
        .sum()
}

/// The cost of one run of `check`, in billions of instructions.
fn cost(input: &GateInput<'_>, check: &GateCheck) -> f64 {
    let cost = check
        .history
        .as_ref()
        .map_or(check.family_median_cost, |history| history.median_cost);
    cost.billions(input.billions_per_cpu_second)
}

/// The chance that `check` fails after the change: certain for a check that has never run.
fn probability(input: &GateInput<'_>, check: &GateCheck) -> f64 {
    let Some(history) = &check.history else {
        return 1.0;
    };
    let areas: Vec<AreaRecord> = input
        .areas
        .iter()
        .map(|area| history.areas.get(area).copied().unwrap_or_default())
        .collect();
    probability_over_areas(&areas, check.family_rate)
}

/// What the greedy selection reads of `check` as a unit of its own: its score, and the cost of
/// running it, without its family's start-up. Tip verification's split uses it to leave out of
/// [`plan`] the checks that `choose` cannot pick.
pub(crate) fn alone(input: &GateInput<'_>, check: &GateCheck) -> (f64, f64) {
    let unit = unit(input, vec![check]);
    (unit.score(), unit.run_cost)
}

/// The cost of one run of `check` in billions of instructions, as a [`Left`] of the plan has it.
pub(crate) fn run_cost(input: &GateInput<'_>, check: &GateCheck) -> f64 {
    cost(input, check)
}

fn unit<'a>(input: &GateInput<'a>, members: Vec<&'a GateCheck>) -> Unit<'a> {
    let probability = members
        .iter()
        .map(|check| probability(input, check))
        .fold(0.0, f64::max);
    let total: f64 = members.iter().map(|check| cost(input, check)).sum();
    let running = || members.iter().filter(|check| !check.cached);
    let run_cost = running().map(|check| cost(input, check)).sum();
    let needs = running()
        .flat_map(|check| check.needs.iter().map(String::as_str))
        .collect();
    Unit {
        probability,
        cost: total,
        run_cost,
        needs,
        members,
    }
}

/// Groups `checks`, which are sorted by name, into units: one per group, one per check without.
fn units<'a>(input: &GateInput<'a>, checks: Vec<&'a GateCheck>) -> Vec<Unit<'a>> {
    let mut groups: BTreeMap<&str, Vec<&GateCheck>> = BTreeMap::new();
    let mut units = Vec::new();
    for check in checks {
        match &check.group {
            Some(group) => groups.entry(group.as_str()).or_default().push(check),
            None => units.push(unit(input, vec![check])),
        }
    }
    units.extend(groups.into_values().map(|members| unit(input, members)));
    units
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
