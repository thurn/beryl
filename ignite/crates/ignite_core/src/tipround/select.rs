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
//! - A check past the budget whose newest result is older than [`super::STALE_S`] at the round's
//!   start (or [`super::HELD_STALE_S`] while `master` is held back) also runs before `master`
//!   moves, oldest first, within a quarter of the budget.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::budget::Budget;
use crate::gate::{self, GateCheck, GateInput};
use crate::ids::CheckName;
use crate::score::BILLIONS_PER_CPU_SECOND;
use crate::time::Timestamp;

use super::RoundBudget;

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
/// which decides which checks are stale: one is stale when its newest result is more than
/// `stale_s` seconds old ([`super::STALE_S`], or [`super::HELD_STALE_S`] while `master` is held).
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
    stale_s: f64,
) -> Selection {
    select_with(to_run, recheck, areas, scored, budget, start, stale_s, true)
}

/// [`select`], with `narrow` saying whether to leave out of [`gate::plan`] the candidates it
/// cannot choose ([`could_matter`]). The tests compare the two.
#[allow(clippy::too_many_arguments)]
pub(super) fn select_with(
    to_run: &[ToRun<'_>],
    recheck: &[&CheckName],
    areas: &[String],
    scored: &[GateCheck],
    budget: &Budget,
    start: Timestamp,
    stale_s: f64,
    narrow: bool,
) -> Selection {
    let record: HashMap<&CheckName, &GateCheck> = scored.iter().map(|c| (&c.check, c)).collect();
    let mut figures = RoundBudget {
        seconds: budget.seconds,
        rate: budget.rate,
        ..RoundBudget::default()
    };
    let mut forced: HashSet<&CheckName> = HashSet::new();
    let mut portable: HashSet<&CheckName> = HashSet::new();
    let mut eligible: Vec<&GateCheck> = Vec::new();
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
                eligible.push(scored);
            }
            found => {
                figures.carried += u32::from(run.carried);
                figures.forced += 1;
                figures.forced_billions += found.map_or(0.0, |c| cost(c));
                forced.insert(run.check);
            }
        }
    }
    let empty = Empty::default();
    let input = |checks| plan_input(areas, checks, &empty);
    // The candidates `plan` could choose; the others are past the budget whatever it decides.
    let (kept, past) = if narrow {
        split_out(&input(&[]), eligible, budget, start, stale_s)
    } else {
        (eligible, Vec::new())
    };
    let candidates: Vec<GateCheck> = kept
        .into_iter()
        .map(|scored| GateCheck {
            edited: false,
            inputs_changed: false,
            digest_changed: false,
            cached: false,
            needs: Vec::new(),
            ..scored.clone()
        })
        .collect();
    let plan = gate::plan(&input(&candidates), budget);
    let past: Vec<(&CheckName, f64)> = past
        .into_iter()
        .map(|c| (&c.check, gate::run_cost(&input(&[]), c)))
        .collect();
    figures.within = count(plan.run.len());
    figures.within_billions = plan.scored_cost;
    let stale = stale(&plan, &record, budget, start, stale_s);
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
            .map(|left| (&left.check, left.cost))
            .chain(past.iter().copied())
    };
    let after_names: HashSet<&CheckName> = after_master().map(|(check, _)| check).collect();
    figures.after = count(after_names.len());
    figures.after_billions = after_master().map(|(_, cost)| cost).sum();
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

/// Empty sets for the parts of a [`GateInput`] a split leaves empty.
#[derive(Default)]
struct Empty {
    products: BTreeSet<String>,
    checks: BTreeSet<CheckName>,
}

/// What the split asks of `gate::plan` over `checks`: no landing, and nothing unbuilt, deleted or
/// paid.
fn plan_input<'a>(areas: &'a [String], checks: &'a [GateCheck], empty: &'a Empty) -> GateInput<'a> {
    GateInput {
        areas,
        checks,
        unbuilt: &empty.products,
        landing: None,
        deleted_inputs: &empty.checks,
        recent_product_catches: &[],
        paid: &empty.checks,
        billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
    }
}

/// `eligible` split into those that could change the split ([`could_matter`]) and the rest.
fn split_out<'c>(
    input: &GateInput<'_>,
    eligible: Vec<&'c GateCheck>,
    budget: &Budget,
    start: Timestamp,
    stale_s: f64,
) -> (Vec<&'c GateCheck>, Vec<&'c GateCheck>) {
    let keep = could_matter(input, &eligible, budget, start, stale_s);
    let (kept, past): (Vec<_>, Vec<_>) = eligible.into_iter().zip(keep).partition(|(_, k)| *k);
    (
        kept.into_iter().map(|(c, _)| c).collect(),
        past.into_iter().map(|(c, _)| c).collect(),
    )
}

/// Which of `eligible` could change the split: those `gate::plan` might choose by score, and
/// those [`stale`] might move before `master`. The rest are past the budget whatever the others
/// are, so leaving them out of `plan` gives the same split, and a round of tens of thousands of
/// checks does not score and sort them all in `plan`.
///
/// `plan`'s greedy choice takes units best first until one would pass the budget, and after that
/// only units that add nothing. So a check alone in its unit (no `group`), that costs something,
/// and that comes after the point where the running costs, without start-ups, already pass the
/// budget, is never chosen: the true running cost, which adds start-ups and grouped units, passes
/// the budget no later. `stale` walks the checks past the budget oldest first until one does not
/// fit in its share; counting only the checks left out by score, which are surely past the budget,
/// gives a walk that stops no earlier, so every check it could reach is kept. Grouped and held
/// checks are always kept.
fn could_matter(
    input: &GateInput<'_>,
    eligible: &[&GateCheck],
    budget: &Budget,
    start: Timestamp,
    stale_s: f64,
) -> Vec<bool> {
    let mut keep = vec![false; eligible.len()];
    let mut order: Vec<(f64, f64, usize)> = Vec::new();
    for (index, check) in eligible.iter().enumerate() {
        if check.group.is_some() || check.held {
            keep[index] = true;
            continue;
        }
        let (score, run_cost) = gate::alone(input, check);
        if run_cost <= 0.0 {
            keep[index] = true;
        }
        order.push((score, run_cost, index));
    }
    order.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| eligible[a.2].check.cmp(&eligible[b.2].check))
    });
    let limit = budget.billions();
    let mut spent = 0.0;
    for (_, run_cost, index) in order {
        keep[index] = true;
        spent += run_cost;
        if spent > limit {
            break;
        }
    }
    let mut old: Vec<(Option<Timestamp>, usize)> = eligible
        .iter()
        .enumerate()
        .filter(|(_, check)| {
            check.history.is_some()
                && !check.held
                && check
                    .last_result
                    .is_none_or(|at| start.seconds_since(at) > stale_s)
        })
        .map(|(index, check)| (check.last_result, index))
        .collect();
    old.sort_by(|(a, x), (b, y)| {
        a.cmp(b)
            .then_with(|| eligible[*x].check.cmp(&eligible[*y].check))
    });
    let stale_limit = budget.seconds * budget.rate / 4.0;
    let mut spent = 0.0;
    for (_, index) in old {
        let surely_left = !keep[index];
        keep[index] = true;
        if surely_left {
            spent += gate::run_cost(input, eligible[index]);
            if spent > stale_limit {
                break;
            }
        }
    }
    keep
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

/// The checks `plan` leaves past the budget whose newest result is older than `stale_s` at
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
    stale_s: f64,
) -> Vec<&'p gate::Left> {
    let mut old: Vec<(Option<Timestamp>, &gate::Left)> = plan
        .after_master()
        .filter_map(|left| {
            let check = record.get(&left.check)?;
            let stale = check.history.is_some()
                && !check.held
                && check
                    .last_result
                    .is_none_or(|at| start.seconds_since(at) > stale_s);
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
