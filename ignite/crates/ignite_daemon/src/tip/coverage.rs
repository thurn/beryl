//! Native checks deferred until after promotion, and the coverage each platform still owes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ignite_core::config::Os;
use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{CachedResult, ResultKey};
use ignite_core::time::Timestamp;
use ignite_core::tipround::{
    DeferredPlatform, PlatformVerification, TipBudgetPlan, TipCoverage, TipCoverageUpdate,
};
use ignite_core::traits::Result;

use super::{TipCheck, TipRun, TipVerifier, Unlisted};
use crate::server::Context;

pub(super) type Deferrals = BTreeMap<Os, Vec<CheckName>>;

pub(super) struct Required {
    pub checks: Vec<TipCheck>,
    pub cached: Vec<Option<CachedResult>>,
    pub unlisted: Vec<Unlisted>,
    pub deferred: Deferrals,
}

pub(super) struct Scope<'a> {
    coverage: &'a TipCoverage,
    fleet_deferred: BTreeSet<Os>,
    pub local: Option<Os>,
    pub catching_up: Option<(Os, &'a DeferredPlatform)>,
    only: Option<Os>,
}

impl<'a> Scope<'a> {
    pub fn new(
        ctx: &Context,
        verifier: &TipVerifier,
        last: &Commit,
        tip: &Commit,
        coverage: &'a TipCoverage,
    ) -> Result<Self> {
        let fleet_deferred = verifier
            .fleet_notice()
            .map_or_else(BTreeSet::new, |notice| {
                let mut deferred = notice.off_platforms;
                deferred.extend(notice.checks_only_platforms);
                deferred.extend(notice.waited_platforms);
                deferred
            });
        let local = verifier.local_platform(ctx);
        let mut catching_up = None;
        if let Some(os) = local
            && let Some(verified) = coverage.platforms.get(&os)
            && let Some(gap) = &verified.deferred
            && ctx.git.is_ancestor(&verified.through, tip)?
        {
            catching_up = Some((os, gap));
        }
        // When master is already at this tip, only the returning platform still needs a round.
        let only = catching_up.filter(|_| last == tip).map(|(os, _)| os);
        Ok(Self {
            coverage,
            fleet_deferred,
            local,
            catching_up,
            only,
        })
    }

    pub fn catch_up_only(&self) -> bool {
        self.only.is_some()
    }

    /// Whether `check` is this machine's and its family has been owed on this platform's gap
    /// for at least [`ignite_core::tipround::OWED_LIMIT_S`] at `now`. Such a check runs first
    /// past the tip budget for a bounded slice even when a newer tip arrives (see `run_after`).
    pub fn overdue(&self, check: &TipCheck, now: Timestamp) -> bool {
        self.catching_up.is_some_and(|(os, gap)| {
            check.key.platform == Some(os) && gap.overdue(now).contains(check.family.as_str())
        })
    }

    /// Whether `check` is this machine's and its family is owed on this platform's gap.
    pub fn in_gap(&self, check: &TipCheck) -> bool {
        self.catching_up.is_some_and(|(os, gap)| {
            check.key.platform == Some(os)
                && (gap.families.is_empty() || gap.families.contains(&check.family))
        })
    }

    /// Whether `check` is this machine's and has already passed in its family's current sweep
    /// of the gap (see [`DeferredPlatform::swept`]), so it runs only after every other check.
    pub fn swept(&self, check: &TipCheck) -> bool {
        self.catching_up.is_some_and(|(os, gap)| {
            check.key.platform == Some(os)
                && gap
                    .swept
                    .get(&check.family)
                    .is_some_and(|last| check.check <= *last)
        })
    }

    pub fn required(
        &self,
        ctx: &Context,
        checks: Vec<TipCheck>,
        unlisted: Vec<Unlisted>,
        defer_platforms: &BTreeMap<String, Vec<Os>>,
    ) -> Result<Required> {
        let (checks, unlisted) = self.select(checks, unlisted);
        let keys: Vec<ResultKey> = checks.iter().map(|check| check.key.clone()).collect();
        let cached = if keys.is_empty() {
            Vec::new()
        } else {
            ctx.hub.lookup(&keys)?
        };
        Ok(self.defer(checks, cached, unlisted, defer_platforms))
    }

    fn select(
        &self,
        mut checks: Vec<TipCheck>,
        mut unlisted: Vec<Unlisted>,
    ) -> (Vec<TipCheck>, Vec<Unlisted>) {
        if let Some(os) = self.only {
            checks.retain(|check| check.key.platform == Some(os));
            unlisted.retain_mut(|missing| {
                missing.platforms.retain(|platform| *platform == os);
                !missing.platforms.is_empty()
            });
        }
        (checks, unlisted)
    }

    pub fn last_good_for(&self, check: &TipCheck) -> Option<&Commit> {
        self.catching_up
            .filter(|(os, gap)| {
                check.key.platform == Some(*os)
                    && (gap.families.is_empty() || gap.families.contains(&check.family))
            })
            .map(|(_, gap)| &gap.last_good)
    }

    fn defer(
        &self,
        checks: Vec<TipCheck>,
        cached: Vec<Option<CachedResult>>,
        mut unlisted: Vec<Unlisted>,
        defer_platforms: &BTreeMap<String, Vec<Os>>,
    ) -> Required {
        let defers_family = |os, family: &str| {
            defer_platforms
                .get(family)
                .is_some_and(|platforms| platforms.contains(&os))
        };
        let mut deferred = Deferrals::new();
        let (checks, cached) = checks
            .into_iter()
            .zip(cached)
            .filter(|(check, hit)| {
                let passed = check.reuse
                    && hit
                        .as_ref()
                        .is_some_and(|hit| matches!(hit.outcome, Outcome::Pass | Outcome::Flaky));
                if let Some(os) = check.key.platform
                    && self.only.is_none()
                    && !passed
                    && (defers_family(os, &check.family) || self.fleet_deferred.contains(&os))
                {
                    deferred.entry(os).or_default().push(check.check.clone());
                    return false;
                }
                true
            })
            .unzip();
        unlisted.retain_mut(|missing| {
            if self.only.is_some() || missing.platforms.is_empty() {
                return true;
            }
            missing.platforms.retain(|os| {
                if defers_family(*os, &missing.family) || self.fleet_deferred.contains(os) {
                    deferred.entry(*os).or_default().push(missing.name.clone());
                    return false;
                }
                true
            });
            missing.reportable &= self.local.is_none_or(|os| missing.platforms.contains(&os));
            !missing.platforms.is_empty()
        });
        Required {
            checks,
            cached,
            unlisted,
            deferred,
        }
    }

    /// After the local gate passes, shares the native results it left until after promotion.
    pub fn publish_budget(&self, ctx: &Context, tip: &Commit, after: &[&TipCheck]) -> Result<()> {
        if let Some(os) = self.local {
            let after: Vec<_> = after
                .iter()
                .filter(|check| check.key.platform == Some(os))
                .map(|check| check.key.clone())
                .collect();
            if !after.is_empty() {
                ctx.hub.put_tip_budget(&TipBudgetPlan {
                    commit: tip.clone(),
                    platform: os,
                    after,
                })?;
            }
        }
        Ok(())
    }

    /// A peer's split excuses only the keys it selected for after promotion.
    pub fn peer_after(
        &self,
        ctx: &Context,
        tip: &Commit,
        checks: &[TipCheck],
    ) -> Result<HashSet<ResultKey>> {
        if self.only.is_some() {
            return Ok(HashSet::new());
        }
        budget_after(
            ctx,
            tip,
            checks
                .iter()
                .filter(|check| !check.runnable && check.reuse && !check.is_build()),
        )
    }

    pub fn record_deferrals(
        &self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        deferred: &Deferrals,
    ) -> Result<()> {
        // Save the gap before pushing master, so a crash between the two cannot lose the
        // first missed tip or its blame range.
        for (&platform, checks) in deferred {
            let families = if self.fleet_deferred.contains(&platform) {
                BTreeSet::new()
            } else {
                checks
                    .iter()
                    .map(|check| check.family().to_owned())
                    .collect()
            };
            self.advance(
                ctx,
                platform,
                tip,
                &CoverageChange::Defer {
                    last_good: last,
                    families,
                },
            )?;
        }
        Ok(())
    }

    pub fn record_pass(
        &self,
        ctx: &Context,
        tip: &Commit,
        checks: &[TipCheck],
        verdicts: &HashMap<ResultKey, TipRun>,
        unlisted: &[Unlisted],
        deferred_here: Option<&BTreeSet<String>>,
    ) -> Result<bool> {
        let Some(os) = self
            .local
            .filter(|_| deferred_here.is_some() || self.catching_up.is_some())
        else {
            return Ok(false);
        };
        let mut still_unverified = deferred_here.cloned().unwrap_or_default();
        let swept = self.sweep(os, checks, verdicts, &mut still_unverified);
        for missing in unlisted
            .iter()
            .filter(|missing| missing.platforms.contains(&os))
        {
            still_unverified.insert(missing.family.clone());
        }
        if still_unverified.is_empty() {
            self.advance(ctx, os, tip, &CoverageChange::Clear)?;
            return Ok(true);
        }
        self.advance(
            ctx,
            os,
            tip,
            &CoverageChange::Narrow {
                remaining: still_unverified,
                swept,
            },
        )?;
        Ok(false)
    }

    /// Advances each family's sweep over this tip's `verdicts` for `os`, adding to
    /// `still_unverified` each family whose sweep is not finished, and returns how far each of
    /// those has got. A family's checks are walked in name order from where its sweep stood
    /// (see [`DeferredPlatform::swept`]) for as long as they passed. A family whose walk
    /// reaches its last check has passed in full since its sweep began. With no sweep under way
    /// that means every check passed at this tip, as before sweeps existed.
    fn sweep(
        &self,
        os: Os,
        checks: &[TipCheck],
        verdicts: &HashMap<ResultKey, TipRun>,
        still_unverified: &mut BTreeSet<String>,
    ) -> BTreeMap<String, CheckName> {
        let gap = self.catching_up.map(|(_, gap)| gap);
        let mut by_family: BTreeMap<&str, Vec<&TipCheck>> = BTreeMap::new();
        for check in checks.iter().filter(|check| check.key.platform == Some(os)) {
            by_family.entry(&check.family).or_default().push(check);
        }
        let mut swept = BTreeMap::new();
        for (family, mut members) in by_family {
            members.sort_by(|a, b| a.check.cmp(&b.check));
            let from = gap.and_then(|gap| gap.swept.get(family));
            let mut reached = from;
            let mut finished = true;
            for check in members
                .iter()
                .filter(|check| from.is_none_or(|last| check.check > *last))
            {
                let passed = verdicts
                    .get(&check.key)
                    .is_some_and(|run| matches!(run.outcome, Outcome::Pass | Outcome::Flaky));
                if !passed {
                    finished = false;
                    break;
                }
                reached = Some(&check.check);
            }
            if !finished {
                still_unverified.insert(family.to_owned());
                if let Some(last) = reached {
                    swept.insert(family.to_owned(), last.clone());
                }
            }
        }
        swept
    }

    /// `ours`, the sweep positions this round reached, merged with `theirs`, those of the gap
    /// as it now stands, for each of `families`. Two verifiers of a platform sweep the same
    /// family from the same position, so the further of the two holds. A family whose sweep
    /// began again since this round read the gap (its `owed_since` changed) keeps only the
    /// gap's position, since this round's started from the earlier sweep.
    fn merged_sweep(
        &self,
        families: &BTreeSet<String>,
        ours: &BTreeMap<String, CheckName>,
        theirs: &DeferredPlatform,
    ) -> BTreeMap<String, CheckName> {
        let read = self.catching_up.map(|(_, gap)| gap);
        families
            .iter()
            .filter_map(|family| {
                let same_sweep = read.is_none_or(|read| {
                    !read.families.contains(family)
                        || read.owed_since.get(family) == theirs.owed_since.get(family)
                });
                let mine = ours.get(family).filter(|_| same_sweep);
                let position = match (mine, theirs.swept.get(family)) {
                    (Some(mine), Some(other)) => Some(mine.max(other)),
                    (mine, other) => mine.or(other),
                };
                position.map(|position| (family.clone(), position.clone()))
            })
            .collect()
    }

    /// Compare commits by ancestry and retry if another round updated the platform meanwhile.
    /// An old defer cannot reopen a gap already covered by an equal or newer passing tip.
    fn advance(
        &self,
        ctx: &Context,
        platform: Os,
        tip: &Commit,
        change: &CoverageChange<'_>,
    ) -> Result<()> {
        let mut expected = self.coverage.platforms.get(&platform).cloned();
        loop {
            if let Some(prior) = &expected
                && !ctx.git.is_ancestor(&prior.through, tip)?
            {
                return Ok(());
            }
            let (replacement_deferred, checks_deferred) = match change {
                CoverageChange::Clear => {
                    if expected
                        .as_ref()
                        .is_some_and(|prior| prior.through == *tip && prior.deferred.is_none())
                    {
                        return Ok(());
                    }
                    (None, false)
                }
                CoverageChange::Defer {
                    last_good,
                    families,
                } => {
                    let deferred = match expected.as_ref().and_then(|prior| prior.deferred.as_ref())
                    {
                        Some(prior) => widened(prior, families, ctx.clock.now()),
                        None => DeferredPlatform {
                            since: tip.clone(),
                            last_good: (*last_good).clone(),
                            families: families.clone(),
                            owed_since: owed_now(families.iter(), ctx.clock.now()),
                            swept: BTreeMap::new(),
                        },
                    };
                    if expected.as_ref().is_some_and(|prior| {
                        prior.through == *tip && prior.deferred.as_ref() == Some(&deferred)
                    }) {
                        return Ok(());
                    }
                    (Some(deferred), !self.fleet_deferred.contains(&platform))
                }
                CoverageChange::Narrow { remaining, swept } => {
                    let Some(gap) = expected.as_ref().and_then(|prior| prior.deferred.as_ref())
                    else {
                        return Ok(());
                    };
                    let next_families: BTreeSet<String> = if gap.families.is_empty() {
                        remaining.clone()
                    } else {
                        gap.families.intersection(remaining).cloned().collect()
                    };
                    let next_swept = self.merged_sweep(&next_families, swept, gap);
                    if next_families.is_empty() {
                        (None, false)
                    } else if !gap.families.is_empty()
                        && next_families == gap.families
                        && next_swept == gap.swept
                    {
                        return Ok(());
                    } else {
                        (
                            Some(DeferredPlatform {
                                since: gap.since.clone(),
                                last_good: gap.last_good.clone(),
                                owed_since: gap
                                    .owed_since
                                    .iter()
                                    .filter(|(family, _)| next_families.contains(*family))
                                    .map(|(family, since)| (family.clone(), *since))
                                    .collect(),
                                families: next_families,
                                swept: next_swept,
                            }),
                            true,
                        )
                    }
                }
            };
            let update = TipCoverageUpdate {
                platform,
                checks_deferred,
                expected,
                replacement: PlatformVerification {
                    through: tip.clone(),
                    deferred: replacement_deferred,
                },
            };
            if ctx.hub.update_tip_coverage(&update)? {
                return Ok(());
            }
            expected = ctx.hub.tip_coverage()?.platforms.remove(&platform);
        }
    }
}

/// `prior` with `families` added. A family already owed keeps its time, and one newly owed
/// starts at `now`. An empty set on either side means the whole platform is owed.
fn widened(
    prior: &DeferredPlatform,
    families: &BTreeSet<String>,
    now: Timestamp,
) -> DeferredPlatform {
    let families: BTreeSet<String> = if prior.families.is_empty() || families.is_empty() {
        BTreeSet::new()
    } else {
        prior.families.union(families).cloned().collect()
    };
    let mut owed_since = owed_now(families.difference(&prior.families), now);
    owed_since.extend(
        prior
            .owed_since
            .iter()
            .filter(|(family, _)| families.contains(*family))
            .map(|(family, since)| (family.clone(), *since)),
    );
    DeferredPlatform {
        since: prior.since.clone(),
        last_good: prior.last_good.clone(),
        swept: prior
            .swept
            .iter()
            .filter(|(family, _)| families.contains(*family))
            .map(|(family, last)| (family.clone(), last.clone()))
            .collect(),
        families,
        owed_since,
    }
}

fn owed_now<'a>(
    families: impl Iterator<Item = &'a String>,
    now: Timestamp,
) -> BTreeMap<String, Timestamp> {
    families.map(|family| (family.clone(), now)).collect()
}

enum CoverageChange<'a> {
    Clear,
    Defer {
        last_good: &'a Commit,
        families: BTreeSet<String>,
    },
    /// The families still owed, and how far the sweep of each has got.
    Narrow {
        remaining: BTreeSet<String>,
        swept: BTreeMap<String, CheckName>,
    },
}

/// Only keys from a plan published for this exact commit can wait until after promotion.
pub(super) fn budget_after<'a>(
    ctx: &Context,
    tip: &Commit,
    checks: impl Iterator<Item = &'a TipCheck>,
) -> Result<HashSet<ResultKey>> {
    let platforms: BTreeSet<_> = checks.filter_map(|check| check.key.platform).collect();
    if platforms.is_empty() {
        return Ok(HashSet::new());
    }
    let mut selection = ctx.hub.tip_selection(tip)?;
    let mut after = HashSet::new();
    for os in platforms {
        if let Some(keys) = selection.as_mut().and_then(|plan| plan.native.remove(&os)) {
            after.extend(keys);
        } else if let Some(plan) = ctx.hub.tip_budget(tip, os)? {
            // An older verifier publishes its native deferrals after its local gate passes.
            after.extend(plan.after);
        }
    }
    Ok(after)
}

impl TipVerifier {
    /// Which of `failed` passed at `last`, the commit `master` is at, on a platform still
    /// catching up on checks deferred past an earlier promotion.
    ///
    /// The gap's `last_good` is where every check of the platform last passed together, and it
    /// stays there until one round passes them all. A check that passed at `master` was not
    /// left unverified by the gap, so its failure is blamed from `master` and a stall may
    /// revert its culprit. On 2026-11-25 a gap opened the evening before had not closed, so
    /// every macOS and Windows failure was blamed from a commit 265 landings back and no stall
    /// could revert it: a Windows lint held `master` for six hours and a count check for hours
    /// more, and the count check's search named landings from the day before.
    pub(super) fn passed_at_master(
        &self,
        ctx: &Context,
        scope: &Scope<'_>,
        last: &Commit,
        tip: &Commit,
        failed: &[&TipCheck],
    ) -> HashSet<CheckName> {
        let behind: Vec<&TipCheck> = failed
            .iter()
            .copied()
            .filter(|check| scope.last_good_for(check).is_some_and(|good| good != last))
            .collect();
        if last == tip || behind.is_empty() {
            return HashSet::new();
        }
        let listing = match self.work.cached_checks(ctx, last) {
            Ok(Some(set)) => set.listing,
            Ok(None) => return HashSet::new(),
            Err(error) => {
                eprintln!("ignite: master {last}: could not read kept listings: {error}");
                return HashSet::new();
            }
        };
        let at_master: Vec<&TipCheck> = listing
            .checks
            .iter()
            .filter(|listed| {
                listed.reuse
                    && behind.iter().any(|check| {
                        check.check == listed.check && check.key.platform == listed.key.platform
                    })
            })
            .collect();
        if at_master.is_empty() {
            return HashSet::new();
        }
        let keys: Vec<ResultKey> = at_master.iter().map(|check| check.key.clone()).collect();
        let Ok(results) = ctx.hub.lookup(&keys) else {
            return HashSet::new();
        };
        at_master
            .into_iter()
            .zip(results)
            .filter(|(_, hit)| {
                hit.as_ref()
                    .is_some_and(|hit| matches!(hit.outcome, Outcome::Pass | Outcome::Flaky))
            })
            .map(|(check, _)| check.check.clone())
            .collect()
    }
}
