//! Files the regression of a failure that a round sees while `master` is held back as soon as
//! the failing family finishes, instead of after the round (see `held`).
//!
//! While `master` is held back, a round does not stop at a failure: it runs every family it
//! selected, then the checks past the budget, and only then reports its verdict and searches
//! for each failure's culprit, which is when the regression ticket used to be filed. Other
//! platforms' rounds at the same tip meanwhile end waiting on that round's checks, and the hub
//! gives such a round an hour (`CANDIDATE_FAILURE_GRACE_SECONDS` in its upkeep) before it
//! counts as unable to finish. On 2026-12-09 two crossing landings broke four checks at 20:54Z
//! during a nine-hour stall, and their regression ticket was filed only at 21:57Z. For that
//! hour nobody owned the failure, and `ignite release --await-tip` refused because no failure
//! had a repair.
//!
//! So a held round hands each runnable failure without a ticket to the pooled culprit search as
//! soon as its family's runs return, as `defer` does for unproven checks after a verdict. The
//! ticket exists while the round goes on with its other families. The round's own culprit
//! search then skips the check, because it is already reported, unless the search may end in a
//! revert, which only the round can make. The hub keeps one regression ticket per check.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{FoundBy, LandingRegression, RegressionReport, ResultKey};
use ignite_core::tipround::CulpritSearch;

use super::coverage::Scope;
use super::split::Split;
use super::{TipCheck, TipRun, TipVerifier, tail};
use crate::server::Context;

/// Why the round did not search for the culprit itself, as the regression report says.
pub(super) const WHY: &str = "master was held back, so tip verification filed the failure as \
     soon as its family finished, went on with its other checks, and left the search to the pool";

/// The failures a held round may file as soon as it sees them, and those it filed.
#[derive(Default)]
pub(super) struct HeldFiling {
    /// Each check that may be filed, by its exact key, with the last commit known to pass it.
    eligible: HashMap<ResultKey, (TipCheck, Commit)>,
    /// The keys filed so far in this round.
    filed: Mutex<HashSet<ResultKey>>,
}

impl HeldFiling {
    /// The names of the checks this round filed.
    pub(super) fn filed_checks(&self) -> HashSet<CheckName> {
        self.filed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|key| key.check.clone())
            .collect()
    }
}

impl TipVerifier {
    /// Chooses which of the checks `split` runs before `master` moves the round files as
    /// soon as they fail: only while `master` is held back, and only runnable checks that have
    /// no open regression in `regressions` nor an earlier report. A failure the round's own
    /// search may end by reverting the landing that caused it is left to that search, because
    /// a revert files no ticket: a build's, and with `[revert]` reverts configured, a protected
    /// or proven check's (see `can_revert_non_build` in `verify`).
    pub(super) fn prepare_held_filing(
        &mut self,
        ctx: &Context,
        last: &Commit,
        scope: &Scope,
        split: &Split<'_>,
        regressions: &HashSet<CheckName>,
    ) {
        self.held_filing = HeldFiling::default();
        if !self.held_back {
            return;
        }
        let rules = &ctx.config.rules;
        let revert = &ctx.config.revert;
        let proven = if revert.replayed || revert.stall_minutes.is_some() {
            Some(self.work.proven_checks(rules))
        } else {
            None
        };
        let may_revert = |check: &TipCheck| {
            proven.as_ref().is_some_and(|proven| {
                rules.is_protected(check.check.as_str()) || proven.contains(&check.check)
            })
        };
        self.held_filing.eligible = split
            .within
            .iter()
            .chain(&split.recheck)
            .filter(|check| {
                check.runnable
                    && !check.is_build()
                    && !regressions.contains(&check.check)
                    && !self.reported.contains(&check.key)
                    && !may_revert(check)
            })
            .map(|check| {
                let good = scope.last_good_for(check).unwrap_or(last).clone();
                (check.key.clone(), ((*check).clone(), good))
            })
            .collect();
    }

    /// Hands each failure in `runs`, which ran on this machine, of a check chosen by
    /// [`TipVerifier::prepare_held_filing`] and not yet filed to the pooled culprit search.
    pub(super) fn file_held_failures<'a>(
        &self,
        ctx: &Context,
        tip: &Commit,
        runs: impl Iterator<Item = &'a TipRun>,
    ) {
        let filing = &self.held_filing;
        if filing.eligible.is_empty() {
            return;
        }
        for run in runs.filter(|run| run.outcome == Outcome::Fail) {
            let Some(key) = run.failure_key.as_ref() else {
                continue;
            };
            let Some((check, last_good)) = filing.eligible.get(key) else {
                continue;
            };
            if !filing
                .filed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.clone())
            {
                continue;
            }
            // The run is this machine's own, so its output file can be read for the report.
            let output = run
                .output
                .as_deref()
                .map(|output| tail(output, &HashSet::from([output.to_owned()])))
                .unwrap_or_default();
            let failure = LandingRegression {
                report: RegressionReport {
                    check: check.check.clone(),
                    first_bad: tip.clone(),
                    last_good: last_good.clone(),
                    caused_by: None,
                    output,
                    suspects: Vec::new(),
                    platform: check.key.platform,
                    search: Some(CulpritSearch::NotRun {
                        why: WHY.to_owned(),
                    }),
                    found_by: FoundBy::TipVerification,
                    detected_at: Some(tip.clone()),
                },
                inputs: check.inputs.to_vec(),
                input_hash: None,
            };
            if let Err(error) = ctx.hub.handoff_regression(&failure) {
                // The round's own search reports it after the verdict instead.
                eprintln!(
                    "ignite: regression of {} not filed while master is held: {error}",
                    check.check
                );
                filing
                    .filed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(key);
            }
        }
    }

    /// Records the round's filings in `reported`, so neither its culprit search nor `defer`
    /// files them again.
    pub(super) fn settle_held_filing(&mut self) {
        let filed: Vec<ResultKey> = self
            .held_filing
            .filed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect();
        self.reported.extend(filed);
    }
}
