//! Which of a round's checks run before `master` moves: the tip budget's split (see "Tip
//! verification" in `docs/ignite.md`). The daemon's tip verifier and the fleet simulator both
//! call [`select`], so the simulator replays the same choice the daemon makes.
//!
//! - Checks the budget cannot move run before `master` moves whatever it says: checks with no
//!   record, always checks, checks with an open regression ticket, checks the caller marks
//!   ineligible (a build check, a check whose cached results are not trusted), and carried
//!   checks, which an earlier failed round selected and never ran. Cached failures being run
//!   again are forced too, and the caller passes them apart.
//! - The rest are scored by [`gate::plan`] with no threshold: the best within the budget run
//!   before `master` moves, the others after.
//! - A check past the budget whose newest result is older than [`STALE_S`] at the round's start
//!   also runs before `master` moves, oldest first, within a quarter of the budget.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::budget::Budget;
use crate::gate::{self, GateCheck, GateInput};
use crate::ids::CheckName;
use crate::score::BILLIONS_PER_CPU_SECOND;
use crate::time::Timestamp;

use super::{RoundBudget, STALE_S};

/// One check a round set out to run, as the split sees it.
#[derive(Clone, Copy, Debug)]
pub struct ToRun<'a> {
    pub check: &'a CheckName,
    /// Its result is not specific to a platform.
    pub portable: bool,
    /// The budget may put it after `master` moves: it is not a build check, its cached results
    /// are trusted and it has no open regression ticket.
    pub eligible: bool,
    /// An earlier failed round selected it and never ran it.
    pub carried: bool,
}

/// What [`select`] decided.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// The checks that run after `master` moves. Every other check of the round runs before.
    pub after: BTreeSet<CheckName>,
    /// The split's figures. `unrun` counts every check past the budget, by family, until the
    /// round runs them.
    pub budget: RoundBudget,
    /// What the portable checks before `master` moves spend, with each family's start-up once.
    pub portable_billions: f64,
}

/// Splits `to_run` by `budget`, with `scored` the hub's record of the checks (frozen at the start
/// of the UTC day) over `areas`, the areas the landings since `master` touched. `recheck` are
/// cached failures being run again, which are forced and counted. `start` is the round's start,
/// which decides which checks are stale.
///
/// The split is a function of its arguments alone, so two machines, or two rounds at different
/// loads, split the same checks alike.
pub fn select(
    to_run: &[ToRun<'_>],
    recheck: &[&CheckName],
    areas: &[String],
    scored: &[GateCheck],
    budget: &Budget,
    start: Timestamp,
) -> Selection {
    let record: HashMap<&CheckName, &GateCheck> = scored.iter().map(|c| (&c.check, c)).collect();
    let mut figures = RoundBudget {
        seconds: budget.seconds,
        rate: budget.rate,
        ..RoundBudget::default()
    };
    let mut forced: HashSet<&CheckName> = HashSet::new();
    let mut portable: HashSet<&CheckName> = HashSet::new();
    let mut candidates: Vec<GateCheck> = Vec::new();
    for check in recheck {
        figures.forced += 1;
        figures.forced_billions += record.get(check).map_or(0.0, |c| cost(c));
    }
    for run in to_run {
        match record.get(run.check) {
            Some(scored)
                if run.eligible
                    && !run.carried
                    && !scored.always
                    && scored.regression.is_none() =>
            {
                if run.portable {
                    portable.insert(run.check);
                }
                candidates.push(GateCheck {
                    edited: false,
                    inputs_changed: false,
                    digest_changed: false,
                    cached: false,
                    needs: Vec::new(),
                    ..(*scored).clone()
                });
            }
            found => {
                figures.carried += u32::from(run.carried);
                figures.forced += 1;
                figures.forced_billions += found.map_or(0.0, |c| cost(c));
                forced.insert(run.check);
            }
        }
    }
    let plan = gate::plan(
        &GateInput {
            areas,
            checks: &candidates,
            unbuilt: &BTreeSet::new(),
            landing: None,
            deleted_inputs: &BTreeSet::new(),
            recent_product_catches: &[],
            paid: &BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        budget,
    );
    figures.within = count(plan.run.len());
    figures.within_billions = plan.scored_cost;
    let stale = stale(&plan, &record, budget, start);
    figures.stale = count(stale.len());
    figures.stale_billions = stale.iter().map(|left| left.cost).sum();
    let stale_names: HashSet<&CheckName> = stale.iter().map(|left| &left.check).collect();
    let before_master = plan
        .run
        .iter()
        .map(|check| (&check.check, check.cost))
        .chain(stale.iter().map(|left| (&left.check, left.cost)));
    let portable_billions = portable_cost(before_master, &portable, &record);
    let after_master = || {
        plan.after_master()
            .filter(|left| !stale_names.contains(&left.check))
    };
    let after_names: HashSet<&CheckName> = after_master().map(|left| &left.check).collect();
    figures.after = count(after_names.len());
    figures.after_billions = after_master().map(|left| left.cost).sum();
    let after: BTreeSet<CheckName> = after_names
        .into_iter()
        .filter(|name| !forced.contains(name))
        .cloned()
        .collect();
    // The checks past the budget count as unrun until they run after `master` moves; a round
    // that does not move `master` leaves them for a later round.
    let mut unrun: BTreeMap<String, u32> = BTreeMap::new();
    for run in to_run.iter().filter(|run| after.contains(run.check)) {
        *unrun.entry(run.check.family().to_owned()).or_default() += 1;
    }
    figures.unrun = unrun;
    Selection {
        after,
        budget: figures,
        portable_billions,
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// One run's cost in billions of instructions: the check's median, or its family's.
fn cost(check: &GateCheck) -> f64 {
    check
        .history
        .as_ref()
        .map_or(check.family_median_cost, |h| h.median_cost)
        .billions(BILLIONS_PER_CPU_SECOND)
}

/// What the portable ones among `checks`, with their costs, spend before `master` moves, with
/// the start-up of each of their families once.
fn portable_cost<'c>(
    checks: impl Iterator<Item = (&'c CheckName, f64)>,
    portable: &HashSet<&CheckName>,
    record: &HashMap<&CheckName, &GateCheck>,
) -> f64 {
    let mut families = HashSet::new();
    checks
        .filter(|(check, _)| portable.contains(check))
        .map(|(check, cost)| {
            let startup = if families.insert(check.family()) {
                record[check]
                    .family_startup
                    .billions(BILLIONS_PER_CPU_SECOND)
            } else {
                0.0
            };
            cost + startup
        })
        .sum()
}

/// The checks `plan` leaves past the budget whose newest result is older than [`STALE_S`] at
/// `start`, or that have a record and no result, oldest first and then by name, as many as fit
/// in a quarter of `budget`. A held check (see [`GateCheck::held`]) stays after `master` moves.
///
/// The checks past the budget run only after `master` moves, and a newer `staging` tip ends that
/// part of the round, so while landings flow a check that scores low and whose inputs change at
/// every tip could go unrun for good: on 2026-12-10 one went 15 hours and about 100 landings
/// without a result, and was found broken only once landings had been frozen.
fn stale<'p>(
    plan: &'p gate::GatePlan,
    record: &HashMap<&CheckName, &GateCheck>,
    budget: &Budget,
    start: Timestamp,
) -> Vec<&'p gate::Left> {
    let mut old: Vec<(Option<Timestamp>, &gate::Left)> = plan
        .after_master()
        .filter_map(|left| {
            let check = record.get(&left.check)?;
            let stale = check.history.is_some()
                && !check.held
                && check
                    .last_result
                    .is_none_or(|at| start.seconds_since(at) > STALE_S);
            stale.then_some((check.last_result, left))
        })
        .collect();
    old.sort_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.check.cmp(&y.check)));
    let limit = budget.seconds * budget.rate / 4.0;
    let mut spent = 0.0;
    let mut moved = Vec::new();
    for (_, left) in old {
        if spent + left.cost > limit {
            break;
        }
        spent += left.cost;
        moved.push(left);
    }
    moved
}
