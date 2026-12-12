//! A gate that fails on checks which already fail at the tip the landing was rebased onto
//! (see "Landing" in `docs/ignite.md`).
//!
//! On 2026-11-19 a landing that changed one check manifest was refused for about 28 findings of
//! `source:check-inputs` that an earlier landing had introduced. The gate left a check out as
//! known to fail only once tip verification had filed its regression ticket, so between a fault
//! landing and that ticket, every landing whose change touched the check's inputs failed on it,
//! and the session rightly would not fix another ticket's fault.
//!
//! Now, when every fault of a gate is a check failure that its rerun confirmed, the landing
//! asks whether each of those checks also fails at the tip it was rebased onto. It runs them in
//! a landing tree checked out at that tip, each from the result cache where that tip's input
//! hash has a result. Each check that fails there too is filed with the hub as a regression at
//! once. The historical culprit search runs separately. When every failure fails at the tip
//! too, the gate runs again with those checks left out as known to fail, and the checks that
//! already passed come from the cache. A check that passes at the tip or whose regression
//! could not be filed refuses the landing.
//!
//! A landing by verdict gates on its base, which may be older than the tip. When every failure
//! there is a regression whose fix the hub records as landed between that base and the tip, the
//! landing skips the comparison at the base, which would build the base in a landing tree only
//! to find the failures there, and rebases onto the tip at once (see
//! [`Landing::fixed_since_base`]).
//!
//! A check that fails at the tip counts as known to fail even when its failure in the landing
//! says something else, such as more findings: the adapters report no list of findings that
//! could be compared.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{
    BaselineFailure, BaselineResolution, FixSource, FoundBy, LandingRegression, RegressionReport,
    ResultKey,
};
use ignite_core::tipround::CulpritSearch;
use ignite_core::traits::Error;

use super::env::{CheckVerdict, GateTree};
use super::passes::Passed;
use super::{Landing, Rebased, short};
use crate::checks::{Carried, Excused, GateRun, RunOptions, UnfiledRegression};
use crate::server::Context;
use crate::steps;

/// Returned by [`Landing::gate_pass`] when `staging` advanced and touched an input of a check
/// that failed at `pass.rebased.onto`. `partial` keeps every unaffected passing family from the
/// gate run so the next pass carries them over instead of restarting from scratch.
pub(super) struct MovedTip {
    pub tip: Commit,
    pub partial: Box<GateRun>,
}

/// What one pass of a landing gates, and where.
pub(super) struct Pass<'a> {
    /// The name the landing leases landing trees under.
    pub holder: &'a str,
    pub tree: &'a GateTree,
    /// `tree` is a landing tree this landing holds, which may be checked out at the tip for a
    /// moment when no other landing tree is free. A ticket tree may not: it holds the branch.
    pub borrowable: bool,
    pub rebased: &'a Rebased,
    pub options: &'a RunOptions,
    pub carried: Option<&'a Carried>,
    /// The last gate of this landing that passed, whose verdicts `carried` carries over.
    pub earlier: Option<&'a Passed>,
    /// `rebased.onto` is the tip, so a check failing there too is filed as a regression and
    /// left out. A landing by verdict gates on its base, which may be older than the tip and
    /// even than `master`: a check failing there may be fixed at the tip, so it is not filed,
    /// and the landing is refused with the advice to rebase.
    pub onto_tip: bool,
    /// The checks whose open regressions the landing ticket holds. One that fails at the base
    /// too is not this change's fault: it is left out as known to fail, and the ticket stays
    /// open for it (see [`own_failing_at_base`]).
    pub own: &'a BTreeSet<CheckName>,
}

impl Landing {
    /// Runs the gate, leaving out the checks in `excused` as known to fail. When every fault is
    /// a confirmed failure of a check that fails at the tip too, adds those checks to
    /// `excused` and runs the gate again. If staging advances during the gate or baseline check
    /// and touches an input of a confirmed failing check, returns the new tip and the partial
    /// passing families for the caller to rebase and carry over before filing any regression.
    pub(super) fn gate_pass(
        &self,
        ctx: &Context,
        pass: &Pass<'_>,
        excused: &mut Excused,
    ) -> Result<GateRun, MovedTip> {
        loop {
            let gated = self
                .gate
                .run(ctx, pass.tree, pass.options, pass.carried, excused);
            let mut gated = match pass.earlier {
                Some(earlier) if pass.carried.is_some() => earlier.merge(gated),
                _ => gated,
            };
            // A check left out as known to fail still runs when the change edits its own
            // file, and then its failure is the change's.
            let Some(failed) = gated
                .confirmed_failures()
                .filter(|failed| !failed.iter().any(|c| excused.contains_key(c)))
            else {
                if !pass.onto_tip && !steps::stop_requested() && gated.has_incomplete() {
                    gated.fails_at_older_base = true;
                }
                return Ok(gated);
            };
            if steps::stop_requested() {
                return Ok(gated);
            }
            if self.fixed_since_base(ctx, pass, &failed, &mut gated) {
                return Ok(gated);
            }
            let verdicts = match self.at_base(ctx, pass, &failed) {
                Ok(compared) => compared,
                Err(why) => {
                    self.gate.tip_unknown(&failed, pass.options);
                    gated.base = Some(format!("not compared with the tip: {why}"));
                    return Ok(gated);
                }
            };
            let own = own_failing_at_base(pass, &failed, &verdicts);
            if !own.is_empty() {
                let Some(ticket) = &pass.options.ticket else {
                    return Ok(gated);
                };
                for check in &own {
                    excused.insert(check.clone(), ticket.clone());
                }
            }
            // The gate runs again with them left out, listed under the landing ticket in
            // `known_failing`.
            let failed: Vec<CheckName> = failed.into_iter().filter(|c| !own.contains(c)).collect();
            if failed.is_empty() {
                continue;
            }
            if !pass.onto_tip {
                let at_base: Vec<String> = verdicts
                    .iter()
                    .filter(|v| v.outcome == Outcome::Fail && failed.contains(&v.check))
                    .map(|v| v.check.to_string())
                    .collect();
                if at_base.len() == failed.len() {
                    gated.base = Some(format!(
                        "not compared with the tip: {} fails at the base {} as well, which may \
                         be older than the tip; `ignite sync` rebases onto the tip, then land again",
                        at_base.join(", "),
                        short(&pass.rebased.onto)
                    ));
                    gated.fails_at_older_base = true;
                    return Ok(gated);
                }
            }
            let confirmed: Vec<&CheckVerdict> = verdicts
                .iter()
                .filter(|verdict| verdict.outcome == Outcome::Fail)
                .collect();
            if pass.onto_tip && !confirmed.is_empty() {
                if steps::stop_requested() {
                    return Ok(gated);
                }
                match file_confirmed_failures(
                    ctx,
                    &pass.rebased.onto,
                    &confirmed,
                    gated.run.failed_keys.iter(),
                    excused,
                ) {
                    Ok(unfiled) => gated.unfiled_regressions = unfiled,
                    Err(ConfirmError::Moved(current)) => {
                        return Err(MovedTip {
                            tip: current,
                            partial: Box::new(without_failed_families(gated, &failed)),
                        });
                    }
                    Err(ConfirmError::TipError(error)) => {
                        gated.base = Some(format!("could not confirm the staging tip: {error}"));
                        return Ok(gated);
                    }
                }
            }
            describe_unresolved(
                &mut gated,
                &failed,
                &verdicts,
                pass,
                &ctx.config.repository.staging,
            );
            if gated.base.is_some() {
                return Ok(gated);
            }
        }
    }

    /// Whether every check in `failed` is a regression the hub records as fixed between the
    /// landing's older base and the staging tip: its first bad commit is the base or an
    /// ancestor of it, and the commit that fixed it is not in the base but is in the tip. The
    /// failures then fail at the base too, and the tip holds their fixes, so comparing them at
    /// the base would only confirm what the landing does next anyway: rebase onto the tip and
    /// gate there, where a check that still fails is compared and filed as usual. If so, marks
    /// `gated` as failing at an older base and says why in its `base`. `false` when the base is
    /// the tip, when any check lacks such a fix or holds one of the landing ticket's own
    /// regressions, or when the commits cannot be read.
    ///
    /// In the week to 2026-12-10, comparisons at an older base built the client in a landing
    /// tree for about 28 core-hours, and at least 6 of them only rediscovered regressions that
    /// a landed fix had already closed.
    fn fixed_since_base(
        &self,
        ctx: &Context,
        pass: &Pass<'_>,
        failed: &[CheckName],
        gated: &mut GateRun,
    ) -> bool {
        if pass.onto_tip || failed.is_empty() || failed.iter().any(|c| pass.own.contains(c)) {
            return false;
        }
        let base = &pass.rebased.onto;
        let Ok(tip) = ctx.git.tip(&ctx.config.repository.staging) else {
            return false;
        };
        if tip == *base {
            return false;
        }
        let ancestor = |a: &Commit, b: &Commit| ctx.git.is_ancestor(a, b).unwrap_or(false);
        let fixed = |check: &CheckName| {
            self.gate.fixes(check).iter().any(|fix| {
                let (Some(first_bad), Some(fixing)) = (&fix.first_bad, &fix.fixing_commit) else {
                    return false;
                };
                fix.source == FixSource::Regression
                    && ancestor(first_bad, base)
                    && !ancestor(fixing, base)
                    && ancestor(fixing, &tip)
            })
        };
        if !failed.iter().all(fixed) {
            return false;
        }
        let names: Vec<&str> = failed.iter().map(CheckName::as_str).collect();
        gated.fails_at_older_base = true;
        gated.base = Some(format!(
            "not compared with the base: {} failed at the base {} as well, and their fixes \
             landed on {} {} since",
            names.join(", "),
            short(base),
            ctx.config.repository.staging,
            short(&tip)
        ));
        true
    }

    /// Runs `checks` at the tip the landing was rebased onto: in a free landing tree checked
    /// out there, or else in the landing's own landing tree, which is then checked out at the
    /// rebased commit again. `Err` says why neither could be done.
    fn at_base(
        &self,
        ctx: &Context,
        pass: &Pass<'_>,
        checks: &[CheckName],
    ) -> Result<Vec<CheckVerdict>, String> {
        let onto = &pass.rebased.onto;
        let n = checks.len();
        let word = if n == 1 { "check" } else { "checks" };
        steps::step(format!(
            "running {n} failing {word} at the tip {}",
            short(onto)
        ));
        let holder = format!("{}:base", pass.holder);
        if let Ok(compared) = self.checks_in_landing_tree(ctx, &holder, onto, checks, pass.options)
        {
            return Ok(compared);
        }
        if !pass.borrowable {
            return Err(NO_FREE_TREE.to_owned());
        }
        // The landing's own tree, asked for again under the landing's name, is checked out at
        // the tip and then back at the rebased commit, which the gate runs on again.
        let moved = self.trees.lease_landing(pass.holder, onto);
        if !matches!(&moved, Ok(Some(tree)) if tree.tree == pass.tree.tree) {
            self.trees
                .lease_landing(pass.holder, &pass.rebased.head)
                .map_err(|e| e.to_string())?;
            return Err(format!(
                "{} could not be checked out at the tip",
                pass.tree.tree
            ));
        }
        let compared = self.gate.run_checks(ctx, pass.tree, checks, pass.options);
        match self.trees.lease_landing(pass.holder, &pass.rebased.head) {
            Ok(Some(tree)) if tree.tree == pass.tree.tree => Ok(compared),
            _ => Err(format!(
                "{} could not be checked out at the rebased commit again",
                pass.tree.tree
            )),
        }
    }

    /// Runs the selected checks at `commit` in a landing tree and frees the tree afterward.
    pub(super) fn checks_in_landing_tree(
        &self,
        ctx: &Context,
        holder: &str,
        commit: &Commit,
        checks: &[CheckName],
        options: &RunOptions,
    ) -> Result<Vec<CheckVerdict>, Error> {
        self.checks_and_families_in_landing_tree(ctx, holder, commit, checks, &[], options)
    }

    /// [`Landing::checks_in_landing_tree`] for `checks` and every check of each of `families`,
    /// in the free landing tree that built the most of the products those families need.
    pub(super) fn checks_and_families_in_landing_tree(
        &self,
        ctx: &Context,
        holder: &str,
        commit: &Commit,
        checks: &[CheckName],
        families: &[String],
        options: &RunOptions,
    ) -> Result<Vec<CheckVerdict>, Error> {
        let tree = self
            .lease_tree_for(holder, commit, families)?
            .ok_or_else(|| Error::Conflict(NO_FREE_TREE.to_owned()))?;
        Ok(self.run_in_landing_tree(ctx, &tree, commit, checks, families, options))
    }

    /// Leases the free landing tree, checked out at `commit`, that built the most of the
    /// products `families` need; `None` when every landing tree is busy.
    pub(super) fn lease_tree_for(
        &self,
        holder: &str,
        commit: &Commit,
        families: &[String],
    ) -> Result<Option<GateTree>, Error> {
        let builds = self.gate.build_families();
        let mut products: Vec<String> = families
            .iter()
            .filter_map(|family| builds.get(family))
            .flatten()
            .cloned()
            .collect();
        products.sort();
        products.dedup();
        if products.is_empty() {
            self.trees.lease_landing(holder, commit)
        } else {
            self.trees
                .lease_landing_for_products(holder, commit, &products)
        }
    }

    /// Runs `checks` and every check of `families` in the leased landing tree `tree`, then
    /// frees it, recording that its builds match `commit`.
    pub(super) fn run_in_landing_tree(
        &self,
        ctx: &Context,
        tree: &GateTree,
        commit: &Commit,
        checks: &[CheckName],
        families: &[String],
        options: &RunOptions,
    ) -> Vec<CheckVerdict> {
        let verdicts = self
            .gate
            .run_checks_and_families(ctx, tree, checks, families, options);
        if let Err(error) = self.trees.release_landing(&tree.tree, Some(commit)) {
            eprintln!("ignite: landing tree {} not freed: {error}", tree.tree);
        }
        verdicts
    }
}

/// Why a landing that needed a landing tree at once found none.
pub(super) const NO_FREE_TREE: &str = "no landing tree is free";

/// The checks of the landing ticket's own regressions (`pass.own`) that failed in the gate and
/// fail at the base as well: in strict mode the tip the landing was rebased onto, by verdict its
/// base. The change did not break them, so they no longer refuse the landing; the landing then
/// releases its ticket instead of closing it (see `crate::claim::off_checks::Held::settle`). A
/// check of the ticket that passes at the base and fails in the gate still refuses it, because
/// the change broke it.
///
/// A regression ticket once held 52 checks from eight landings, two of which had never passed,
/// and its worker's fix for the first was refused three times because the gate ran every check
/// the ticket held as a check the change fixes.
fn own_failing_at_base(
    pass: &Pass<'_>,
    failed: &[CheckName],
    verdicts: &[CheckVerdict],
) -> BTreeSet<CheckName> {
    verdicts
        .iter()
        .filter(|v| v.outcome == Outcome::Fail && failed.contains(&v.check))
        .filter(|v| pass.own.contains(&v.check))
        .map(|v| v.check.clone())
        .collect()
}

/// Records what the baseline check found for each failure that still refuses the landing.
fn describe_unresolved(
    gated: &mut GateRun,
    failed: &[CheckName],
    verdicts: &[CheckVerdict],
    pass: &Pass<'_>,
    staging: &str,
) {
    let base = short(&pass.rebased.onto);
    let mut unresolved = Vec::new();
    for check in failed {
        let outcome = verdicts
            .iter()
            .find(|v| v.check == *check)
            .map(|v| v.outcome);
        match outcome {
            Some(Outcome::Fail) if !pass.onto_tip => {
                unresolved.push(format!("{check} fails at the older base too"));
            }
            Some(Outcome::Fail) => match gated.unfiled_regressions.get(check) {
                Some(UnfiledRegression::Passed) => gated.passes_at_base.push(check.clone()),
                Some(problem) => {
                    unresolved.push(format!("{check} fails at {staging} {base} too. {problem}"));
                }
                None => {}
            },
            Some(Outcome::Pass | Outcome::Flaky) => {
                gated.passes_at_base.push(check.clone());
            }
            Some(Outcome::Incomplete) | None => {
                unresolved.push(format!("{check} has no conclusive result at the base"));
            }
        }
    }
    gated
        .unfiled_regressions
        .retain(|_, problem| *problem != UnfiledRegression::Passed);
    if !gated.passes_at_base.is_empty() {
        let passing: Vec<&str> = gated.passes_at_base.iter().map(CheckName::as_str).collect();
        unresolved.insert(
            0,
            format!(
                "{} passes at {base}, so the failure is this change's",
                passing.join(", ")
            ),
        );
    }
    gated.base = (!unresolved.is_empty()).then(|| unresolved.join(". "));
}

fn verified_ancestor(ctx: &Context, tip: &Commit) -> Result<Commit, Error> {
    let verified = ctx.git.tip(&ctx.config.repository.master)?;
    if !ctx.git.is_ancestor(&verified, tip)? {
        return Err(Error::Conflict(format!(
            "the verified commit {verified} is no longer an ancestor of {tip}"
        )));
    }
    Ok(verified)
}

pub(super) enum ConfirmError {
    Moved(Commit),
    TipError(Error),
}

/// Checks whether staging advanced in a way that could have fixed a confirmed failure, and
/// otherwise files each confirmed failure with the hub. Records successful filings in
/// `excused` and returns the errors for the rest.
pub(super) fn file_confirmed_failures<'a>(
    ctx: &Context,
    onto: &Commit,
    confirmed: &[&CheckVerdict],
    candidate_keys: impl Iterator<Item = &'a ResultKey>,
    excused: &mut Excused,
) -> Result<BTreeMap<CheckName, UnfiledRegression>, ConfirmError> {
    match ctx.git.tip(&ctx.config.repository.staging) {
        Ok(current) if current != *onto && may_have_fixed(ctx, onto, &current, confirmed) => {
            return Err(ConfirmError::Moved(current));
        }
        Ok(_) => {}
        Err(error) => return Err(ConfirmError::TipError(error)),
    }
    let verified = verified_ancestor(ctx, onto);
    let candidate_keys: BTreeMap<_, _> = candidate_keys.map(|key| (&key.check, key)).collect();
    let mut unfiled = BTreeMap::new();
    for verdict in confirmed {
        let candidate = candidate_keys.get(&verdict.check).copied();
        let problem = match file(ctx, onto, &verified, verdict, candidate) {
            Ok(BaselineResolution::Repair { ticket }) => {
                excused.insert(verdict.check.clone(), ticket);
                continue;
            }
            Ok(BaselineResolution::Moved { tip }) => return Err(ConfirmError::Moved(tip)),
            Ok(BaselineResolution::Verification { ticket }) => {
                UnfiledRegression::Verification(ticket)
            }
            Ok(BaselineResolution::Passed) => UnfiledRegression::Passed,
            Err(error) => {
                eprintln!(
                    "ignite: the regression of {} was not filed: {error}",
                    verdict.check
                );
                UnfiledRegression::Filing(error)
            }
        };
        unfiled.insert(verdict.check.clone(), problem);
    }
    Ok(unfiled)
}

/// Whether the commits landed between `onto` and `current` could have fixed any check in
/// `confirmed`. Returns `true` conservatively if the diff fails or any failing check has no
/// recorded input paths.
fn may_have_fixed(
    ctx: &Context,
    onto: &Commit,
    current: &Commit,
    confirmed: &[&CheckVerdict],
) -> bool {
    let Ok(moved) = ctx.git.changed(onto, current) else {
        return true;
    };
    if moved.is_empty() {
        return false;
    }
    confirmed.iter().any(|verdict| {
        verdict.inputs.is_empty()
            || verdict
                .inputs
                .iter()
                .any(|input| moved.iter().any(|path| path == input))
    })
}

/// Drops every family that had a check in `failed`, a non-passing check outcome, an incomplete
/// listing, or an unlisted or build-blocked status from `gated`, keeping all unaffected passing
/// families so the next pass after a rebase can carry them over. When checks were skipped or a
/// build failed without naming specific families, drops all families so no half-run family is
/// carried over.
pub(super) fn without_failed_families(mut gated: GateRun, failed: &[CheckName]) -> GateRun {
    if gated.run.skipped > 0
        || !gated.run.build_failures.is_empty()
        || gated.run.foreign_platform_blocked
    {
        gated.scoped.clear();
        gated.run.outcomes.clear();
        gated.known_failing.clear();
        gated.left_by_family.clear();
        gated.run.cold_families.clear();
    } else {
        let mut bad: BTreeSet<String> = failed
            .iter()
            .map(|check| check.family().to_owned())
            .collect();
        bad.extend(
            gated
                .run
                .failures
                .iter()
                .map(|failure| failure.check.family().to_owned()),
        );
        bad.extend(
            gated
                .run
                .outcomes
                .iter()
                .filter(|(_, outcome)| !matches!(outcome, Outcome::Pass | Outcome::Flaky))
                .map(|(check, _)| check.family().to_owned()),
        );
        bad.extend(
            gated
                .run
                .incomplete_families
                .iter()
                .map(|(family, _)| family.clone()),
        );
        bad.extend(gated.run.unlisted.iter().cloned());
        bad.extend(
            gated
                .run
                .listing_build_failures
                .iter()
                .map(|(family, _)| family.clone()),
        );
        gated.scoped.retain(|family| !bad.contains(family));
        gated
            .run
            .outcomes
            .retain(|(check, _)| !bad.contains(check.family()));
        gated
            .known_failing
            .retain(|(check, _)| !bad.contains(check.family()));
        gated
            .left_by_family
            .retain(|family, _| !bad.contains(family));
        gated
            .run
            .cold_families
            .retain(|family| !bad.contains(family));
    }
    gated.run.passed_keys.retain(|key| {
        gated
            .scoped
            .iter()
            .any(|family| family == key.check.family())
    });
    gated.run.failures.clear();
    gated.run.failed_keys.clear();
    gated.run.incomplete_families.clear();
    gated.run.unlisted.clear();
    gated.run.listing_build_failures.clear();
    gated.run.build_failures.clear();
    gated.run.skipped = 0;
    gated.run.foreign_platform_blocked = false;
    gated
}

/// Builds a [`Passed`] from `partial` when at least one unaffected family passed.
pub(super) fn partial_passed(
    head: &Commit,
    changed: &[String],
    partial: GateRun,
) -> Option<Passed> {
    (!partial.scoped.is_empty()).then(|| Passed::new(head.clone(), changed.to_vec(), partial))
}

/// Resolves the confirmed failure with the hub. A fleet filing can also queue a historical
/// search when there is a verified ancestor to search from.
fn file(
    ctx: &Context,
    tip: &Commit,
    verified: &Result<Commit, Error>,
    verdict: &CheckVerdict,
    candidate: Option<&ResultKey>,
) -> Result<BaselineResolution, Error> {
    let report = RegressionReport {
        check: verdict.check.clone(),
        first_bad: tip.clone(),
        last_good: verified.as_ref().unwrap_or(tip).clone(),
        caused_by: None,
        output: verdict.output.clone(),
        suspects: Vec::new(),
        platform: verdict.platform,
        search: verified.as_ref().err().map(|error| CulpritSearch::NotRun {
            why: format!("the verified ancestor could not be read: {error}"),
        }),
        found_by: FoundBy::Landing,
        detected_at: Some(tip.clone()),
    };
    let evidence = verdict
        .failed_key
        .as_ref()
        .zip(candidate)
        .and_then(|(key, candidate)| {
            (key.check == candidate.check && key.platform == candidate.platform).then(|| {
                BaselineFailure {
                    baseline: tip.clone(),
                    key: key.clone(),
                    candidate_hash: candidate.hash.clone(),
                }
            })
        });
    if let Some(resolved) = ctx.hub.resolve_cloud_baseline(evidence.as_ref())? {
        return Ok(resolved);
    }
    let filed = if report.search.is_some() {
        ctx.hub.regression(&report)?
    } else {
        ctx.hub.landing_regression(&LandingRegression {
            report,
            inputs: verdict.inputs.clone(),
            input_hash: verdict.failed_key.as_ref().map(|key| key.hash.clone()),
        })?
    };
    Ok(BaselineResolution::Repair {
        ticket: filed.ticket,
    })
}
