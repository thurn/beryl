//! A tip round's check set, verdicts and advancement of master.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ignite_core::config::Os;
use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{CachedResult, ResultKey, TipFailure, TipState, TipVerified};
use ignite_core::tipround::TipCandidate;
use ignite_core::traits::Result;

use super::coverage::{Required, Scope};
use super::families::{RunPhase, observe_failed_verdicts};
use super::round::{master_reached, require_running};
use super::state::FailedTip;
use super::{
    ListingPhase, TipCheck, TipOutcome, TipRun, TipSet, TipVerifier, ancestor, candidate, covered,
    green, meter, names_of, settle_runs, split, verdict,
};
use crate::server::Context;

/// The checks of one phase that need a run, separating those that must ignore the cache.
#[derive(Default)]
pub(super) struct RunPlan<'a> {
    pub queued: Vec<&'a TipCheck>,
    pub recheck: Vec<&'a TipCheck>,
}

fn count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

impl TipVerifier {
    pub fn verify(&mut self, ctx: &Context, tip: &Commit) -> Result<TipOutcome> {
        self.verify_selected(ctx, tip, None)
    }

    /// Runs the selected tip's checks, then moves master, reports failures or waits.
    pub(super) fn verify_selected(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        failed_descendant: Option<&Commit>,
    ) -> Result<TipOutcome> {
        self.require_machine_on()?;
        let last = ctx.git.tip(&ctx.config.repository.master)?;
        if last != *tip
            && let Some(descendant) = failed_descendant
            && let Some(by) = ancestor::fallback_replacement(ctx, tip, descendant)?
        {
            return Ok(TipOutcome::Superseded { by });
        }
        self.failed = None;
        self.checking = None;
        *self
            .superseded_since
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.retry_for_stall = None;
        crate::steps::step(format!("verifying tip {tip}"));
        self.master_at_start = Some(last.clone());
        let coverage = ctx.hub.tip_coverage()?;
        let scope = Scope::new(ctx, self, &last, tip, &coverage)?;
        if last == *tip && !scope.catch_up_only() {
            // `master` already holds the tip: another machine verified it, or someone pushed it
            // by hand. The hub records it, so that it and older tips stop showing as waiting.
            let outcome =
                self.record_verified(ctx, tip, Vec::new(), Vec::new(), failed_descendant)?;
            if let Some(descendant) = failed_descendant {
                self.finish_fallback(ctx, tip, descendant, None)?;
            }
            self.save(ctx);
            return Ok(outcome);
        }
        let (meter, metered) = meter::Meter::start(ctx, self.clocks.clone());
        let mut tally = meter::Tally::default();
        let outcome =
            self.verify_round(&metered, &last, tip, &scope, &mut tally, failed_descendant);
        self.checking = None;
        *self
            .superseded_since
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.save(ctx);
        meter::send(ctx, &meter.finish(ctx, tip, &tally));
        let outcome = outcome?;
        if let Some(descendant) = failed_descendant
            && matches!(
                outcome,
                TipOutcome::Verified | TipOutcome::VerifiedWithDeferrals { .. }
            )
        {
            self.finish_fallback(ctx, tip, descendant, None)?;
        }
        Ok(outcome)
    }

    /// Verifies a tip that still has checks to run, counting runs and cache hits
    /// in `tally`.
    #[allow(clippy::too_many_lines)]
    fn verify_round(
        &mut self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        scope: &Scope,
        tally: &mut meter::Tally,
        failed_descendant: Option<&Commit>,
    ) -> Result<TipOutcome> {
        self.own_outputs.clear();
        self.reverted.clear();
        self.round_builds.clear();
        self.listed.clear();
        self.send_reverts(ctx);
        let replaced_fallback = || match failed_descendant {
            Some(descendant) => ancestor::fallback_replacement(ctx, tip, descendant),
            None => Ok(None),
        };
        let mut verdicts = HashMap::new();
        let mut pending_green = None;
        let mut listing = if ctx.config.repository.green.is_some() {
            let mut builds = self.work.checks(ctx, tip, ListingPhase::Build)?;
            require_running()?;
            self.record_listing(&builds);
            self.start_checking(ctx, tip, scope);
            let local = builds
                .checks
                .iter()
                .filter(|check| check.runnable)
                .cloned()
                .collect();
            let Required { checks, cached, .. } =
                scope.required(ctx, local, Vec::new(), &builds.defer_platforms)?;
            let build = self.plan_runs(ctx, tip, checks.iter().zip(cached), &mut verdicts);
            tally.cached = count(verdicts.len());
            if let Some(by) = self.run_build(ctx, tip, &checks, &build, &mut verdicts, tally)? {
                return Ok(TipOutcome::Superseded { by });
            }

            // The last verifier to finish its local builds can see the other platforms'
            // listings and results, even if those verifiers have moved on to ordinary listings.
            require_running()?;
            builds.append(self.work.checks(ctx, tip, ListingPhase::PeerBuild)?);
            let Required {
                checks, unlisted, ..
            } = scope.required(
                ctx,
                builds.checks.clone(),
                builds.unlisted.clone(),
                &builds.defer_platforms,
            )?;
            let before = verdicts.len();
            Self::fill_from_cache(ctx, &checks, &mut verdicts)?;
            tally.cached = tally.cached.saturating_add(count(verdicts.len() - before));
            require_running()?;
            if let Some(by) = candidate::ends_checks(ctx, tip, &self.superseded_since) {
                return Ok(TipOutcome::Superseded { by });
            }
            if let Some(by) = replaced_fallback()? {
                return Ok(TipOutcome::Superseded { by });
            }
            if last != tip && !green::advance_if_ready(ctx, tip, &checks, &unlisted, &verdicts) {
                pending_green = Some((checks, unlisted));
            }
            builds
        } else {
            TipSet::default()
        };
        let phase = if ctx.config.repository.green.is_some() {
            ListingPhase::Other
        } else {
            ListingPhase::All
        };
        let other = self.work.checks(ctx, tip, phase)?;
        self.record_listing(&other);
        self.start_checking(ctx, tip, scope);
        listing.append(other);
        self.round_builds = listing
            .checks
            .iter()
            .filter(|check| check.is_build() && check.runnable)
            .cloned()
            .collect();
        require_running()?;
        let mut regressions: HashSet<CheckName> = ctx
            .hub
            .open_regressions()
            .unwrap_or_default()
            .into_iter()
            .map(|regression| regression.check)
            .collect();
        let covered_by = self.work.covered_by();
        let potentially_covered: HashSet<_> = listing
            .checks
            .iter()
            .filter(|check| covered_by.contains_key(&check.family))
            .map(|check| check.check.clone())
            .collect();
        let authoritative_listings = listing.authoritative_listings;
        let Required {
            checks,
            cached,
            unlisted,
            mut deferred,
        } = scope.required(
            ctx,
            covered::drop_covered(
                listing.checks,
                &covered_by,
                &regressions,
                (!scope.catch_up_only()).then_some(&listing.defer_platforms),
            ),
            listing.unlisted,
            &listing.defer_platforms,
        )?;
        let is_build = |check: &TipCheck| ctx.config.repository.green.is_some() && check.is_build();
        let before = verdicts.len();
        let plan = self.plan_runs(
            ctx,
            tip,
            checks
                .iter()
                .zip(cached)
                .filter(|(check, _)| !is_build(check)),
            &mut verdicts,
        );
        tally.cached = tally.cached.saturating_add(count(verdicts.len() - before));
        if let Some((builds, unlisted_builds)) = &pending_green {
            // A native verifier may have finished its checks while we listed the other families.
            Self::fill_from_cache(ctx, builds, &mut verdicts)?;
            require_running()?;
            if let Some(by) = candidate::ends_checks(ctx, tip, &self.superseded_since) {
                return Ok(TipOutcome::Superseded { by });
            }
            if green::advance_if_ready(ctx, tip, builds, unlisted_builds, &verdicts) {
                pending_green = None;
            }
        }

        // Coverage and deferrals still decide which failures hold master. The green phase
        // considered build checks on their own, before any covering family could be listed.
        let broken = checks.iter().filter(|check| is_build(check)).any(|check| {
            verdicts
                .get(&check.key)
                .is_some_and(|run| run.outcome == Outcome::Fail)
        });
        if last != tip {
            observe_failed_verdicts(ctx, tip, checks.iter(), &verdicts);
        }
        let split = self.split(ctx, last, tip, &plan, scope, &regressions, &unlisted)?;
        require_running()?;
        let runnable_failure = |verdicts: &HashMap<ResultKey, TipRun>,
                                regressions: &HashSet<CheckName>| {
            last != tip
                && checks.iter().any(|check| {
                    check.runnable
                        && (!split.is_after(check) || regressions.contains(&check.check))
                        && verdicts
                            .get(&check.key)
                            .is_some_and(|run| run.outcome == Outcome::Fail)
                })
        };
        if let Some(by) = candidate::ends_checks(ctx, tip, &self.superseded_since) {
            return Ok(TipOutcome::Superseded { by });
        }
        // A failure that already has an open regression ticket does not stop the round from
        // running its other checks: it fails at every tip until someone fixes it, and a round
        // that stopped at it would never run the checks of any later breakage (the checks of
        // `client-interface` that a landing then found failing were left unrun this way).
        let unticketed_failure =
            |verdicts: &HashMap<ResultKey, TipRun>, regressions: &HashSet<CheckName>| {
                last != tip
                    && checks.iter().any(|check| {
                        check.runnable
                            && !split.is_after(check)
                            && !regressions.contains(&check.check)
                            && verdicts
                                .get(&check.key)
                                .is_some_and(|run| run.outcome == Outcome::Fail)
                    })
            };
        tally.budget.clone_from(&split.budget);
        split::note_deferred(tally, &deferred);
        let mut ran_within = false;
        if !broken && !unticketed_failure(&verdicts, &regressions) {
            // Confirm cached failures before unrelated batches so a newer tip can be
            // selected as soon as the failure repeats.
            let (confirm, cache_disabled): (Vec<_>, Vec<_>) =
                split.recheck.iter().copied().partition(|check| check.reuse);
            self.run_rechecks(ctx, tip, &checks, &confirm, &mut verdicts, tally);
            require_running()?;
            if last != tip {
                observe_failed_verdicts(ctx, tip, confirm.into_iter(), &verdicts);
            }
            if !unticketed_failure(&verdicts, &regressions) {
                ran_within = true;
                let phase = if scope.catch_up_only() {
                    RunPhase::AfterMaster
                } else {
                    RunPhase::BeforeMaster
                };
                let (newer, runs, elsewhere) = self.run_families(ctx, tip, &split.within, phase)?;
                split::note_elsewhere(tally, &elsewhere);
                let unrun_if_superseded = newer.as_ref().map(|_| {
                    split::unrun(
                        split
                            .within
                            .iter()
                            .chain(&cache_disabled)
                            .chain(&split.after),
                        &runs,
                        &elsewhere,
                    )
                });
                self.record_runs(&checks, runs, &mut verdicts, tally);
                if let Some(by) = newer {
                    if !runnable_failure(&verdicts, &regressions)
                        || master_reached(ctx, tip).is_some()
                    {
                        if let Some(left) = unrun_if_superseded {
                            split::note_unrun(tally, left, Some(by.clone()));
                        }
                        return Ok(TipOutcome::Superseded { by });
                    }
                    // The round goes on to report the failure it holds, and leaves unrun what
                    // the newer tip kept from running.
                    if let Some(left) = unrun_if_superseded {
                        split::note_unrun(tally, left, Some(by.clone()));
                    }
                } else {
                    if !unticketed_failure(&verdicts, &regressions) {
                        self.run_rechecks(ctx, tip, &checks, &cache_disabled, &mut verdicts, tally);
                    }
                    // A required failure in another family can stop `run_families` before it
                    // starts every family in `split.within`, so record any check still without
                    // a verdict or elsewhere claim as unrun instead of leaving it out of
                    // `budget.unrun`.
                    split::note_unrun(
                        tally,
                        split::unrun_without_verdict(
                            split.within.iter().chain(&split.after),
                            &verdicts,
                            &elsewhere,
                        ),
                        None,
                    );
                }
            }
        }
        if !ran_within {
            // The round stopped at a failure before it ran the checks it had chosen. Leaving
            // them out of the record made the hub read them as unchanged since the last
            // verified commit, and report them as "not run" rather than as left for a later
            // round.
            split::note_unrun(
                tally,
                split::unrun_without_verdict(
                    split.within.iter().chain(&split.after),
                    &verdicts,
                    &super::families::Elsewhere::new(),
                ),
                None,
            );
        }
        if runnable_failure(&verdicts, &regressions) {
            let failed_keys: Vec<_> = checks
                .iter()
                .filter(|check| {
                    check.runnable
                        && (!split.is_after(check) || regressions.contains(&check.check))
                        && verdicts
                            .get(&check.key)
                            .is_some_and(|run| run.outcome == Outcome::Fail)
                })
                .collect();
            if failed_keys.iter().all(|check| check.reuse) {
                self.failed = Some(FailedTip {
                    commit: tip.clone(),
                    checks: failed_keys.iter().map(|check| check.key.clone()).collect(),
                    round: crate::steps::current().and_then(|activity| activity.handle()),
                });
            }
        }
        let peer_after = scope.peer_after(ctx, tip, &checks)?;
        let after_budget = |check: &TipCheck| {
            split.is_after(check) || (!check.runnable && peer_after.contains(&check.key))
        };
        Self::fill_from_cache(
            ctx,
            checks.iter().filter(|check| !after_budget(check)),
            &mut verdicts,
        )?;
        let needs_confirmation = Self::refresh_deferred(
            ctx,
            checks.iter().filter(|check| after_budget(check)),
            &mut verdicts,
        )?;
        // A regression can open while the checks run. The next listing has to include
        // any newly required check that a covering family may have hidden in this one.
        let mut newly_covered_regressions = Vec::new();
        for regression in ctx.hub.open_regressions().unwrap_or_default() {
            if regressions.insert(regression.check.clone())
                && potentially_covered.contains(&regression.check)
                && !checks.iter().any(|check| check.check == regression.check)
            {
                newly_covered_regressions.push(regression.check);
            }
        }
        if checks
            .iter()
            .filter(|check| {
                check.runnable
                    && (!after_budget(check)
                        || !split::budget_eligible(check, &regressions)
                        || needs_confirmation.contains(&check.key))
            })
            .all(|check| {
                verdicts
                    .get(&check.key)
                    .is_some_and(|run| matches!(run.outcome, Outcome::Pass | Outcome::Flaky))
            })
        {
            scope.publish_budget(ctx, tip, &split.after)?;
        }
        require_running()?;
        if let Some(by) = candidate::replacement(ctx, tip)
            && (!runnable_failure(&verdicts, &regressions) || master_reached(ctx, tip).is_some())
        {
            if let Some(budget) = tally.budget.as_mut() {
                budget.ended_by.get_or_insert_with(|| by.clone());
            }
            return Ok(TipOutcome::Superseded { by });
        }
        if let Some((builds, unlisted_builds)) = pending_green {
            Self::fill_from_cache(ctx, &builds, &mut verdicts)?;
            require_running()?;
            if replaced_fallback()?.is_none() {
                green::advance_if_ready(ctx, tip, &builds, &unlisted_builds, &verdicts);
            }
        }
        self.note_incomplete(ctx, tip, &checks, &verdicts, true);
        self.report_unlisted(ctx, tip, &unlisted);
        self.save(ctx);
        self.require_machine_on()?;
        let explicit_deferred_families: std::collections::BTreeSet<String> = scope
            .local
            .and_then(|os| deferred.get(&os))
            .into_iter()
            .flatten()
            .map(|check| check.family().to_owned())
            .collect();

        let mut failed: Vec<&TipCheck> = Vec::new();
        let mut waiting = newly_covered_regressions;
        let mut blocked_here = unlisted.iter().any(|missing| missing.reportable);
        let now = ctx.clock.now();
        // The checks only another platform's machines can run, with their families.
        let mut elsewhere: BTreeMap<Os, Vec<(CheckName, String)>> = BTreeMap::new();
        for check in &checks {
            let verdict = verdicts.get(&check.key).map(|v| v.outcome);
            let after = after_budget(check)
                && split::budget_eligible(check, &regressions)
                && !needs_confirmation.contains(&check.key);
            if after && matches!(verdict, None | Some(Outcome::Incomplete)) {
                if let Some(os) = check.key.platform {
                    deferred.entry(os).or_default().push(check.check.clone());
                }
                continue;
            }
            match verdict {
                Some(Outcome::Pass | Outcome::Flaky) => {}
                Some(Outcome::Fail) => failed.push(check),
                Some(Outcome::Incomplete) | None => {
                    waiting.push(check.check.clone());
                    blocked_here |= check.runnable
                        && (self
                            .held_off
                            .get(&check.key)
                            .is_some_and(|until| now < *until)
                            || verdicts
                                .get(&check.key)
                                .is_some_and(|run| run.reason.is_some() || run.build.is_some()));
                    if let (false, Some(os)) = (check.runnable, check.key.platform) {
                        elsewhere
                            .entry(os)
                            .or_default()
                            .push((check.check.clone(), check.family.clone()));
                    }
                }
            }
        }
        for missing in &unlisted {
            waiting.push(missing.name.clone());
            for os in missing.platforms.iter().filter(|_| !missing.reportable) {
                elsewhere
                    .entry(*os)
                    .or_default()
                    .push((missing.name.clone(), missing.family.clone()));
            }
        }
        split::note_deferred(tally, &deferred);
        if !failed.is_empty() {
            let keys: Vec<_> = failed.iter().map(|check| check.key.clone()).collect();
            let known = super::sweep::all_ticketed(&failed, &regressions, failed_descendant);
            let recorded = if last == tip {
                Ok(())
            } else {
                // A culprit probe may wait for a build slot. The tip already has a verdict,
                // so record the exact keys and let a newer candidate run before the search.
                // Also report any previously failing check or open regression that passed on
                // this tip so upkeep does not switch off a check that was already repaired
                // while another check still holds `master` back.
                let unverified_commits =
                    ignite_git::refs::commits_between(&ctx.repo, last, tip).unwrap_or_default();
                let previously_failed: HashSet<&CheckName> = self
                    .failed
                    .as_ref()
                    .into_iter()
                    .flat_map(|failed| failed.checks.iter().map(|key| &key.check))
                    .collect();
                let passed: Vec<ResultKey> = checks
                    .iter()
                    .filter(|check| {
                        regressions.contains(&check.check)
                            || previously_failed.contains(&check.check)
                    })
                    .filter(|check| {
                        verdicts.get(&check.key).is_some_and(|run| {
                            matches!(run.outcome, Outcome::Pass | Outcome::Flaky)
                        })
                    })
                    .map(|check| check.key.clone())
                    .collect();
                ctx.hub
                    .tip_verified(&TipVerified {
                        commit: tip.clone(),
                        machine: ctx.machine.clone(),
                        state: TipState::Failed,
                        regression_passes: (failed_descendant.is_none() && !passed.is_empty())
                            .then_some(passed),
                        regression_absences: None,
                        failed_descendant: failed_descendant.cloned(),
                        failure: Some(TipFailure {
                            checks: keys.clone(),
                            unverified_commits,
                        }),
                    })
                    .and_then(|()| {
                        if failed_descendant.is_none() && !known {
                            candidate::allow_newer(ctx, TipCandidate::staging(tip.clone()))?;
                        }
                        Ok(())
                    })
            };
            // Before anything can find the failure recovered: see `defer`.
            if recorded.is_ok() {
                self.hand_off_unproven(ctx, last, tip, scope, &failed, &mut regressions, &verdicts);
            }
            // Checks whose cache is disabled must run again to establish a new verdict.
            // Their older cached passes cannot end a search or requeue a settled tip.
            if recorded.is_ok() && failed.iter().all(|check| check.reuse) {
                self.failed = Some(FailedTip {
                    commit: tip.clone(),
                    checks: keys,
                    round: crate::steps::current().and_then(|activity| activity.handle()),
                });
                self.save(ctx);
                if self.failure_recovered(ctx, tip, None) {
                    return Ok(TipOutcome::Recovered);
                }
            }
            // A platform catching up on checks deferred past an earlier promotion blames from
            // its own last good commit. When that commit is `master` itself, the gap holds no
            // promoted landing and the failure is like any other: refusing it the revert left
            // a Windows lint holding `master` for hours while every tip failed it. A check
            // that passed at `master` was not left unverified by the gap, so it blames from
            // `master` too (see `passed_at_master`).
            let at_master = self.passed_at_master(ctx, scope, last, tip, &failed);
            let prior_for = |check: &TipCheck| {
                scope
                    .last_good_for(check)
                    .filter(|_| !at_master.contains(&check.check))
            };
            let can_revert = |check: &TipCheck| {
                last != tip
                    && check.runnable
                    && (!split.is_after(check) || regressions.contains(&check.check))
            };
            // Unproven checks are reported so upkeep can defer them. Replaying over a newer
            // base explains how a check missed a failure, but does not establish its value.
            let protected = |check: &TipCheck| ctx.config.rules.is_protected(check.check.as_str());
            let revert = &ctx.config.revert;
            let proven = if (revert.replayed || revert.stall_minutes.is_some())
                && failed
                    .iter()
                    .any(|check| !check.is_build() && can_revert(check) && !protected(check))
            {
                self.work.proven_checks(&ctx.config.rules)
            } else {
                BTreeSet::new()
            };
            let can_revert_non_build = |check: &TipCheck| {
                !check.is_build()
                    && can_revert(check)
                    && (protected(check) || proven.contains(&check.check))
            };
            let stall_at = failed
                .iter()
                .any(|check| can_revert_non_build(check))
                .then(|| self.stall_revert_at(ctx, last, tip))
                .flatten();
            let now = ctx.clock.now();
            self.retry_for_stall = stall_at.filter(|at| now < *at).map(|at| (tip.clone(), at));
            let stalled = stall_at.is_some_and(|at| now >= at);
            let replayed = self.replay_revertible(
                ctx,
                last,
                tip,
                failed.iter().copied().filter(|check| {
                    can_revert_non_build(check) && !regressions.contains(&check.check)
                }),
            );

            // A revert must not break a build that passed at the tip; one that already fails
            // here is blamed on its own landing.
            self.round_builds
                .retain(|build| !failed.iter().any(|check| check.check == build.check));
            let entries: Vec<super::culprit::BlameEntry<'_>> = failed
                .iter()
                .map(|check| super::culprit::BlameEntry {
                    check,
                    prior: prior_for(check),
                    output: verdicts.get(&check.key).and_then(|v| v.output.as_deref()),
                    allow_revert: if check.is_build() {
                        can_revert(check)
                            && ctx.config.revert.broken_build
                            && ctx.config.repository.green.is_some()
                    } else {
                        (stalled && can_revert_non_build(check)) || replayed.contains(&check.check)
                    },
                    replayed_only: !(check.is_build() || stalled && can_revert_non_build(check))
                        && replayed.contains(&check.check),
                })
                .collect();
            let blame = self.blame_failed(ctx, last, tip, &regressions, &entries, true)?;
            recorded?;
            let promoted = if failed_descendant.is_none() {
                self.recover_ancestor(ctx, last, tip, &blame, &regressions)
                    .inspect_err(|error| {
                        eprintln!("ignite: tip {tip}: ancestor promotion: {error}");
                    })
                    .unwrap_or(None)
            } else {
                None
            };
            self.sweep(
                ctx,
                last,
                tip,
                scope,
                &checks,
                &split.after,
                &blame.named,
                &regressions,
                &mut verdicts,
                tally,
                known,
            );
            if let Some(descendant) = failed_descendant {
                self.finish_fallback(ctx, tip, descendant, Some(&blame))?;
            }
            return Ok(TipOutcome::Failed {
                checks: names_of(&failed),
                promoted,
            });
        }
        if !waiting.is_empty() {
            let flagged = self.flag_missing_machines(ctx, tip, elsewhere);
            self.save(ctx);
            let unrunnable = flagged?;
            if last != tip && (blocked_here || !unrunnable.is_empty()) {
                let selected = failed_descendant.map_or_else(
                    || TipCandidate::staging(tip.clone()),
                    |descendant| TipCandidate::ancestor(tip.clone(), descendant.clone()),
                );
                candidate::allow_newer(ctx, selected)?;
            }
            waiting.sort();
            waiting.dedup();
            return Ok(TipOutcome::Waiting {
                checks: waiting,
                unrunnable,
            });
        }
        for names in deferred.values_mut() {
            names.sort();
            names.dedup();
        }
        if let Some(by) = replaced_fallback()? {
            if let Some(budget) = tally.budget.as_mut() {
                budget.ended_by.get_or_insert_with(|| by.clone());
            }
            return Ok(TipOutcome::Superseded { by });
        }
        scope.record_deferrals(ctx, last, tip, &deferred)?;
        let regression_passes = checks
            .iter()
            .filter(|check| regressions.contains(&check.check))
            .filter(|check| {
                verdicts
                    .get(&check.key)
                    .is_some_and(|run| matches!(run.outcome, Outcome::Pass | Outcome::Flaky))
            })
            .map(|check| check.key.clone())
            .collect();
        let regression_absences = super::promotion::regression_absences(
            &regressions,
            &unlisted,
            &explicit_deferred_families,
            &authoritative_listings,
        );
        let outcome = if last == tip {
            self.record_verified(
                ctx,
                tip,
                regression_passes,
                regression_absences,
                failed_descendant,
            )?
        } else {
            self.move_master(
                ctx,
                tip,
                regression_passes,
                regression_absences,
                failed_descendant,
            )?
        };
        if outcome != TipOutcome::Verified {
            return Ok(outcome);
        }
        self.run_after(ctx, last, tip, scope, &checks, &split, &mut verdicts, tally)?;
        let deferred_here = scope
            .local
            .is_some_and(|os| deferred.contains_key(&os))
            .then_some(&explicit_deferred_families);
        if scope.record_pass(ctx, tip, &checks, &verdicts, &unlisted, deferred_here)?
            && let Some(os) = scope.local
        {
            deferred.remove(&os);
        }
        Ok(if deferred.is_empty() {
            outcome
        } else {
            TipOutcome::VerifiedWithDeferrals { checks: deferred }
        })
    }

    fn plan_runs<'a>(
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
