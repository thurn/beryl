//! The tip budget: which of a round's checks run before `master` moves, and running the rest
//! afterwards (see "Tip verification" in `docs/ignite.md`).
//!
//! - The first verifier scores its remaining checks as the landing gate does and saves the
//!   split at the candidate before running them. Portable checks and that platform's checks
//!   share `[tip] billions`, or `[tip] seconds` at the `tip` class's rate when it is unset. Other platforms reuse the portable
//!   selection and spend what is left on their native checks. Retries reuse both decisions
//!   even as cache hits arrive. A verifier that could not list one of a decision's families
//!   uses its split for its own round and leaves the decision to one that lists them all.
//! - Some checks run before `master` moves whatever the budget: a cached failure being run
//!   again, an always check, a check with an open regression ticket, and a check with no hub
//!   record. Portable and platform-keyed checks share the budget. A reported failure among
//!   checks past the budget holds `master` on later rounds until its fix lands.
//! - When the checks within the budget, the forced ones and every check already answered pass,
//!   `master` moves. The checks past the budget then run in the same round, in the `tip` class
//!   on whatever cores are free. A failure among them is reported as a regression, which files
//!   its ticket; `master` has already moved and stays. A newer `staging` tip ends them at the
//!   next family or batch, even with batches under way, since the tip loop starts no round
//!   until this one ends. The exception is a family the platform has owed for a day, which
//!   runs first for a bounded slice ([`RunPhase::Owed`]) before yielding to a newer tip.
//!   The checks of an owed family that already passed in its sweep of the gap run last, so
//!   each round carries the sweep on from where the last one stopped (see
//!   [`ignite_core::tipround::DeferredPlatform::swept`]).
//! - The saved split exempts only exact result keys. Required native checks and missing
//!   listings still hold `master`. Unrun native checks past the budget leave a coverage gap
//!   so their platform can catch up after promotion.
//! - When nothing can be scored (the hub or git cannot be read), every check runs before
//!   `master` moves, as before the budget.
//! - A check past the budget whose newest result on its platform, at any input hash, is older
//!   than [`STALE_S`] at the round's start runs before `master` moves, oldest first, within a
//!   quarter of the budget (see `split_by`).
//! - With `repository.green` set, the checks of families declared `builds = true` (the build
//!   checks, which fail when the code does not compile or type-check) are a group of their own,
//!   outside the budget, which the round runs before any other check (see `green`).

use std::collections::{BTreeMap, HashMap, HashSet};

use ignite_core::budget::Budget;
use ignite_core::config::Os;
use ignite_core::gate::{self, GateCheck, GateInput};
use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::ResultKey;
use ignite_core::score::BILLIONS_PER_CPU_SECOND;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{
    PortableTipBudget, RoundBudget, STALE_S, TipSelection, TipSelectionUpdate,
};
use ignite_core::traits::Result;

use super::coverage::Scope;
use super::families::{Elsewhere, RunPhase};
use super::meter::Tally;
use super::run_plan::RunPlan;
use super::{TipCheck, TipRun, TipVerifier, Unlisted, candidate, settle_runs};
use crate::checks::plan::class_rates;
use crate::server::Context;

/// A round's checks to run, split by the tip budget.
pub(super) struct Split<'a> {
    /// The checks to run again, ignoring their cached results, before `master` moves.
    pub recheck: Vec<&'a TipCheck>,
    /// The checks to run before `master` moves: forced and within the budget.
    pub within: Vec<&'a TipCheck>,
    /// The checks to run after `master` moves.
    pub after: Vec<&'a TipCheck>,
    /// The split's figures; `None` when nothing could be scored.
    pub budget: Option<RoundBudget>,
    after_keys: HashSet<ResultKey>,
    portable_billions: f64,
}

impl<'a> Split<'a> {
    fn unbudgeted(queued: &[&'a TipCheck], recheck: &[&'a TipCheck]) -> Self {
        Self {
            recheck: recheck.to_vec(),
            within: queued.to_vec(),
            after: Vec::new(),
            budget: None,
            after_keys: HashSet::new(),
            portable_billions: 0.0,
        }
    }

    fn reuse(
        plan: &RunPlan<'a>,
        saved: &TipSelection,
        platform: Option<Os>,
        regressions: &HashSet<CheckName>,
        carried: &HashSet<CheckName>,
    ) -> Self {
        let mut after_keys: HashSet<_> = saved
            .portable
            .after
            .iter()
            .chain(
                platform
                    .and_then(|os| saved.native.get(&os))
                    .into_iter()
                    .flatten(),
            )
            .cloned()
            .collect();
        for check in &plan.recheck {
            after_keys.remove(&check.key);
        }
        let mut moved = 0;
        for check in plan.queued.iter().filter(|c| carried.contains(&c.check)) {
            moved += u32::from(after_keys.remove(&check.key));
        }
        let (after, within): (Vec<_>, Vec<_>) = plan.queued.iter().copied().partition(|check| {
            after_keys.contains(&check.key) && budget_eligible(check, regressions)
        });
        let budget = RoundBudget {
            reused: true,
            within: u32::try_from(within.len()).unwrap_or(u32::MAX),
            forced: u32::try_from(plan.recheck.len()).unwrap_or(u32::MAX),
            after: u32::try_from(after.len()).unwrap_or(u32::MAX),
            unrun: unrun(after.iter(), &[], &Elsewhere::new()),
            carried: moved,
            ..RoundBudget::default()
        };
        Self {
            recheck: plan.recheck.clone(),
            within,
            after,
            budget: Some(budget),
            after_keys,
            portable_billions: saved.portable.billions,
        }
    }

    /// Whether `check` waits until after `master` moves.
    pub fn is_after(&self, check: &TipCheck) -> bool {
        self.after_keys.contains(&check.key)
    }
}

impl TipVerifier {
    /// Keeps the candidate's selection fixed even when its selected verdicts arrive on
    /// different rounds. A racing proposal has to reuse the winning portable decision.
    /// `unlisted` holds the families this round could not list, whose checks it cannot decide.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn split<'a>(
        &self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        plan: &RunPlan<'a>,
        scope: &Scope<'_>,
        regressions: &HashSet<CheckName>,
        unlisted: &[Unlisted],
    ) -> Result<Split<'a>> {
        if scope.catch_up_only() {
            return Ok(Split::unbudgeted(&plan.queued, &plan.recheck));
        }
        loop {
            let saved = ctx.hub.tip_selection(tip)?;
            if let Some(saved) = &saved
                && scope.local.is_none_or(|os| saved.native.contains_key(&os))
            {
                return Ok(Split::reuse(
                    plan,
                    saved,
                    scope.local,
                    regressions,
                    &self.carried,
                ));
            }
            let local = |check: &&TipCheck| saved.is_none() || check.key.platform == scope.local;
            let queued: Vec<_> = plan.queued.iter().copied().filter(local).collect();
            let recheck: Vec<_> = plan.recheck.iter().copied().filter(local).collect();
            let asked: Vec<_> = queued.iter().chain(&recheck).copied().collect();
            let mut split = Split::unbudgeted(&queued, &recheck);
            let start = ctx.clock.now();
            if !asked.is_empty() {
                let Some(scoring) = self.work.scoring(ctx, last, tip, &asked) else {
                    // A scoring error forces the new work for this round. A selection the hub
                    // already fixed still applies to the portable checks.
                    return Ok(saved.as_ref().map_or(split, |saved| {
                        Split::reuse(plan, saved, scope.local, regressions, &self.carried)
                    }));
                };
                // `[tip] billions`, when set, fixes the budget whatever the day's rate, so the
                // same tip gets the same selection on any day (see `split_by`).
                let rate = class_rates(ctx).tip();
                let portable = saved.as_ref().map_or(0.0, |saved| saved.portable.billions);
                let budget = Budget {
                    threshold: 0.0,
                    seconds: ((ctx.config.tip.budget_billions(rate) - portable) / rate).max(0.0),
                    rate,
                };
                split = split_by(
                    &queued,
                    &recheck,
                    &scoring.areas,
                    &scoring.checks,
                    &budget,
                    regressions,
                    &self.carried,
                    start,
                );
            }
            let update = TipSelectionUpdate {
                commit: tip.clone(),
                platform: scope.local,
                portable: saved.is_none().then(|| PortableTipBudget {
                    after: split
                        .after_keys
                        .iter()
                        .filter(|key| key.platform.is_none())
                        .cloned()
                        .collect(),
                    billions: split.portable_billions,
                }),
                native_after: split
                    .after_keys
                    .iter()
                    .filter(|key| key.platform.is_some() && key.platform == scope.local)
                    .cloned()
                    .collect(),
            };
            let Some(update) = publishable(&update, unlisted, saved.is_some()) else {
                // The decision holds for this round only, beside any portable decision saved.
                return Ok(match saved {
                    None => split,
                    Some(saved) => Split::reuse(
                        plan,
                        &update.apply(Some(saved)).expect("new platform"),
                        scope.local,
                        regressions,
                        &self.carried,
                    ),
                });
            };
            match ctx.hub.update_tip_selection(&update)? {
                None => return Ok(split), // An older hub still uses the local split.
                Some(true) => {
                    return Ok(saved.map_or(split, |saved| {
                        Split::reuse(
                            plan,
                            &update.apply(Some(saved)).expect("new platform"),
                            scope.local,
                            regressions,
                            &self.carried,
                        )
                    }));
                }
                Some(false) if candidate::replacement(ctx, tip).is_some() => {
                    return Ok(Split::unbudgeted(&plan.queued, &plan.recheck));
                }
                Some(false) => {} // Read the winning partition and use it.
            }
        }
    }

    /// Runs the checks past the budget once `master` has moved, and reports a failure among
    /// them as a regression. A newer `staging` tip ends this at the next family or batch, even
    /// with batches under way, so that the tip loop moves on to the round that can move
    /// `master` again; the checks not yet run are in the next tip's set, since nothing stored
    /// a result for them.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_after(
        &mut self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        scope: &super::coverage::Scope<'_>,
        checks: &[TipCheck],
        split: &Split<'_>,
        verdicts: &mut HashMap<ResultKey, TipRun>,
        tally: &mut Tally,
    ) -> Result<()> {
        tally.master_at = Some(ctx.clock.now());
        if split.after.is_empty() {
            return Ok(());
        }
        eprintln!(
            "ignite: master is at {tip}; running the {} checks past the tip budget",
            split.after.len()
        );
        // Families owed for a day run first, for a bounded slice past a newer tip, so that a
        // stream of landings cannot keep them unverified without pinning the verifier for hours.
        // Checks that already passed in their family's sweep of the gap run last, after every
        // check the sweep still needs.
        let now = ctx.clock.now();
        let (swept, unswept): (Vec<&TipCheck>, Vec<&TipCheck>) =
            split.after.iter().partition(|check| scope.swept(check));
        let (owed, rest): (Vec<&TipCheck>, Vec<&TipCheck>) = unswept
            .into_iter()
            .partition(|check| scope.overdue(check, now));
        let (mut runs, mut elsewhere) = (Vec::new(), Elsewhere::new());
        let mut superseded = None;
        for (group, phase) in [
            (owed, RunPhase::Owed),
            (rest, RunPhase::AfterMaster),
            (swept, RunPhase::AfterMaster),
        ] {
            if superseded.is_some() || group.is_empty() {
                continue;
            }
            let (group_superseded, group_runs, group_elsewhere) =
                self.run_families(ctx, tip, &group, phase)?;
            superseded = group_superseded;
            runs.extend(group_runs);
            // A family's swept and unswept checks run in different groups.
            for (family, names) in group_elsewhere {
                elsewhere.entry(family).or_default().extend(names);
            }
        }
        // Until now every check past the budget counted as unrun (see `split_by`).
        let left = unrun(split.after.iter(), &runs, &elsewhere);
        note_elsewhere(tally, &elsewhere);
        note_unrun(tally, left, superseded.clone());
        tally.ran = tally
            .ran
            .saturating_add(u32::try_from(runs.len()).unwrap_or(u32::MAX));
        settle_runs(checks, runs, verdicts, &mut self.own_outputs);
        if let Some(by) = superseded {
            eprintln!("ignite: checks past the tip budget at {tip} left to {by}");
            // The other verifiers of this platform ran batches of the same sweep meanwhile,
            // and their results carry the sweep on past this machine's (see `record_pass`).
            Self::fill_from_cache(
                ctx,
                split
                    .after
                    .iter()
                    .copied()
                    .filter(|check| scope.in_gap(check) && !scope.swept(check)),
                verdicts,
            )?;
            return Ok(());
        }
        Self::fill_from_cache(ctx, checks, verdicts)?;
        // Only these checks' verdicts: the others were noted before `master` moved.
        let after: HashMap<ResultKey, TipRun> = verdicts
            .iter()
            .filter(|(key, _)| split.after_keys.contains(*key))
            .map(|(key, run)| (key.clone(), run.clone()))
            .collect();
        self.note_incomplete(ctx, tip, checks, &after, false);
        let failed: Vec<&TipCheck> = split
            .after
            .iter()
            .copied()
            .filter(|check| {
                verdicts
                    .get(&check.key)
                    .is_some_and(|run| run.outcome == Outcome::Fail)
            })
            .collect();
        // `master` is at `tip` now, so the pass that clears a check is at `last`.
        let at_master = self.passed_at_master(ctx, scope, last, tip, &failed);
        let entries: Vec<super::culprit::BlameEntry<'_>> = failed
            .iter()
            .map(|check| super::culprit::BlameEntry {
                check,
                prior: scope
                    .last_good_for(check)
                    .filter(|_| !at_master.contains(&check.check)),
                output: verdicts
                    .get(&check.key)
                    .and_then(|run| run.output.as_deref()),
                allow_revert: false,
                replayed_only: false,
            })
            .collect();
        self.blame_failed(ctx, last, tip, &HashSet::new(), &entries, false)?;
        Ok(())
    }
}

/// The part of `update` that may be saved as the candidate's selection, or `None` when nothing
/// can be. A saved decision lists only the keys that wait until after promotion, and every
/// verifier that reuses it runs each other check first. So a decision made while a family is
/// unlisted here would put that whole family before promotion on every machine that can list
/// it. On 2026-12-05 multivac, which waits for jarvis to list `client-interface`, saved the
/// macOS decision first, and jarvis then ran all 93,000 interface checks before `master` could
/// move, for 70 to 120 minutes a round instead of about 25. A part with a family unlisted here
/// is left for a verifier that lists them all. `saved` says whether the portable decision is
/// already fixed, since a platform's decision can only be added beside it.
fn publishable(
    update: &TipSelectionUpdate,
    unlisted: &[Unlisted],
    saved: bool,
) -> Option<TipSelectionUpdate> {
    let mut update = update.clone();
    if unlisted.iter().any(|missing| missing.platforms.is_empty()) {
        update.portable = None;
    }
    if update.platform.is_some_and(|os| {
        unlisted
            .iter()
            .any(|missing| missing.platforms.contains(&os))
    }) {
        update.platform = None;
        update.native_after.clear();
    }
    let adds = if saved {
        update.platform.is_some()
    } else {
        update.portable.is_some()
    };
    adds.then_some(update)
}

/// These checks cannot move after promotion, even if their keys are in a saved split.
pub(super) fn budget_eligible(check: &TipCheck, regressions: &HashSet<CheckName>) -> bool {
    check.reuse && !check.is_build() && !regressions.contains(&check.check)
}

/// For each family, how many of `set` have no run among `runs` and were not left to other
/// machines in `elsewhere`.
pub(super) fn unrun<'a>(
    set: impl Iterator<Item = &'a &'a TipCheck>,
    runs: &[TipRun],
    elsewhere: &Elsewhere,
) -> BTreeMap<String, u32> {
    let ran: HashSet<&CheckName> = runs
        .iter()
        .map(|run| &run.check)
        .chain(elsewhere.values().flatten())
        .collect();
    let mut left: BTreeMap<String, u32> = BTreeMap::new();
    for check in set.filter(|check| !ran.contains(&check.check)) {
        *left.entry(check.family.clone()).or_default() += 1;
    }
    left
}

/// For each family, how many of `set` have no verdict yet and were not left to other machines:
/// a round that stopped before it ran them leaves them unrun, whatever the budget said.
pub(super) fn unrun_without_verdict<'a>(
    set: impl Iterator<Item = &'a &'a TipCheck>,
    verdicts: &HashMap<ResultKey, TipRun>,
    elsewhere: &Elsewhere,
) -> BTreeMap<String, u32> {
    let left_elsewhere: HashSet<&CheckName> = elsewhere.values().flatten().collect();
    let mut left: BTreeMap<String, u32> = BTreeMap::new();
    for check in set.filter(|check| {
        !verdicts.contains_key(&check.key) && !left_elsewhere.contains(&check.check)
    }) {
        *left.entry(check.family.clone()).or_default() += 1;
    }
    left
}

/// Records in the round's budget the checks it set out to run and did not, and the newer tip
/// that ended it, if one did. The hub reads them to say why tip verification missed a check.
pub(super) fn note_unrun(tally: &mut Tally, left: BTreeMap<String, u32>, ended_by: Option<Commit>) {
    if let Some(budget) = tally.budget.as_mut() {
        budget.unrun = left;
        budget.ended_by = ended_by;
    }
}

/// Counts in the round's tally the checks it dropped because their platform's results are
/// deferred, by family. The hub reads them to tell such a round from one that found a check
/// unchanged.
pub(super) fn note_deferred(tally: &mut Tally, deferred: &super::coverage::Deferrals) {
    tally.deferred.clear();
    tally.deferred_on.clear();
    for (&platform, names) in deferred {
        for name in names {
            let total = tally.deferred.entry(name.family().to_owned()).or_default();
            *total = total.saturating_add(1);
            tally
                .deferred_on
                .entry(name.family().to_owned())
                .or_default()
                .insert(platform);
        }
    }
}

/// Counts in the round's tally the checks it left to other machines, by family.
pub(super) fn note_elsewhere(tally: &mut Tally, elsewhere: &Elsewhere) {
    for (family, names) in elsewhere {
        let count = u32::try_from(names.len()).unwrap_or(u32::MAX);
        let total = tally.elsewhere.entry(family.clone()).or_default();
        *total = total.saturating_add(count);
    }
}

/// The split of `to_run` by `budget`, with `scored` the hub's record of the checks over `areas`.
/// A check with no record (switched off since it was listed, say) runs before `master` moves.
/// Build, always and open regression checks also run whatever the budget, and so do the
/// checks in `carried`, which an earlier failed round selected and never ran.
///
/// A check past the budget whose newest result is older than [`STALE_S`] at `start`, the
/// round's start, runs before `master` moves too, oldest first, while such checks take at most
/// a quarter of the budget. A check with a record but no result in the cache counts as oldest.
/// The checks past the budget run only after `master` moves, and a newer `staging` tip ends
/// that part of the round, so while landings flow a check that scores low and whose inputs
/// change at every tip could go unrun for good: on 2026-12-10 one went 15 hours and about 100
/// landings without a result, and was found broken only once landings had been frozen. A
/// family whose `stage` holds its checks until `master` moves is left where it is.
///
/// The split is a function of its arguments alone. The hub's records are frozen at the start
/// of each day (`HubHistory::frozen_stats_in`) and `[tip] billions` fixes the budget, so two
/// machines, or two rounds at different loads, split the same checks alike. When each round's
/// own results changed the scores, every failed round picked a different slice of the checks
/// past the budget, and a check whose inputs had not changed was first selected an hour after
/// the landing that broke it.
#[allow(clippy::too_many_arguments)]
fn split_by<'a>(
    to_run: &[&'a TipCheck],
    recheck: &[&'a TipCheck],
    areas: &[String],
    scored: &[GateCheck],
    budget: &Budget,
    regressions: &HashSet<CheckName>,
    carried: &HashSet<CheckName>,
    start: Timestamp,
) -> Split<'a> {
    let record: HashMap<&CheckName, &GateCheck> = scored.iter().map(|c| (&c.check, c)).collect();
    let cost = |check: &GateCheck| {
        check
            .history
            .as_ref()
            .map_or(check.family_median_cost, |h| h.median_cost)
            .billions(BILLIONS_PER_CPU_SECOND)
    };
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
        figures.forced_billions += record.get(&check.check).map_or(0.0, |c| cost(c));
    }
    for check in to_run {
        match record.get(&check.check) {
            Some(scored)
                if budget_eligible(check, regressions)
                    && !carried.contains(&check.check)
                    && !scored.always
                    && scored.regression.is_none() =>
            {
                if check.key.platform.is_none() {
                    portable.insert(&check.check);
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
                figures.carried += u32::from(carried.contains(&check.check));
                figures.forced += 1;
                figures.forced_billions += found.map_or(0.0, |c| cost(c));
                forced.insert(&check.check);
            }
        }
    }
    let plan = gate::plan(
        &GateInput {
            areas,
            checks: &candidates,
            unbuilt: &std::collections::BTreeSet::new(),
            landing: None,
            deleted_inputs: &std::collections::BTreeSet::new(),
            recent_product_catches: &[],
            paid: &std::collections::BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        budget,
    );
    figures.within = u32::try_from(plan.run.len()).unwrap_or(u32::MAX);
    figures.within_billions = plan.scored_cost;
    let stale = stale(&plan, &record, budget, start);
    figures.stale = u32::try_from(stale.len()).unwrap_or(u32::MAX);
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
    figures.after = u32::try_from(after_names.len()).unwrap_or(u32::MAX);
    figures.after_billions = after_master().map(|left| left.cost).sum();
    let (after, within): (Vec<&TipCheck>, Vec<&TipCheck>) = to_run
        .iter()
        .copied()
        .partition(|check| !forced.contains(&check.check) && after_names.contains(&check.check));
    // The checks past the budget count as unrun until they run after `master` moves; a round
    // that does not move `master` leaves them for a later round.
    figures.unrun = unrun(after.iter(), &[], &Elsewhere::new());
    Split {
        after_keys: after.iter().map(|c| c.key.clone()).collect(),
        recheck: recheck.to_vec(),
        within,
        after,
        budget: Some(figures),
        portable_billions,
    }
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

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;
