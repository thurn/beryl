//! Files the regression of a failing check with no record of catching a real defect before
//! any culprit search, so upkeep can switch the check off at once (`[rules] defer_unproven`).
//!
//! Upkeep switches off a check that holds `master` back without a recorded product catch
//! (`ignite_hub::upkeep::unproven_holds`). It used to wait an hour from when the failing tip
//! was first seen, so that a fix already on its way could land first. Two things went wrong:
//!
//! - The wait counted from the tip being seen, and a loaded round often took most of the hour
//!   to reach its verdict. Master then waited the rest of the hour, plus another round once the
//!   check was off, for a fix nobody was writing yet. Over the seven days to 2026-12-02, 80
//!   failed tips failed only on checks that upkeep later switched off this way.
//! - When the hour had already passed at the verdict, upkeep switched the check off within a
//!   minute. The round then found its failure recovered before it searched for the culprit,
//!   and filed no regression. On 2026-12-02 two phone-layout overlap faults in the interface
//!   checks were switched off with no ticket at all.
//!
//! With `defer_unproven`, the round files each such failure through the pooled search as soon as
//! it has recorded the verdict. The ticket exists within seconds, a free machine searches for
//! the culprit and adds it to the ticket, and upkeep switches the check off at its next pass.
//! The tip is then verified again without it. The fix's landing runs the check in its gate and
//! switches it back on, as before. Which checks upkeep may switch off is still the hub's call,
//! from its own record: a check this round hands off but the hub counts as proven only loses
//! its local search, not its place in the gate.

use std::collections::{HashMap, HashSet};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::hub::{FoundBy, LandingRegression, RegressionReport, ResultKey};
use ignite_core::tipround::CulpritSearch;

use super::coverage::Scope;
use super::{TipCheck, TipRun, TipVerifier, tail};
use crate::server::Context;

/// Why the round did not search for the culprit itself, as the regression report says.
pub(super) const WHY: &str = "no fix of this check has changed product behavior, so tip \
     verification filed it at once for upkeep to switch off, and left the search to the pool";

impl TipVerifier {
    /// Hands each of `failed` that is not a build, not protected, not proven and not already
    /// reported to the pooled culprit search, and adds it to `regressions`. Does nothing for a
    /// round at `master` itself, which has no range of landings to search.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hand_off_unproven(
        &mut self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        scope: &Scope,
        failed: &[&TipCheck],
        regressions: &mut HashSet<CheckName>,
        verdicts: &HashMap<ResultKey, TipRun>,
    ) {
        let rules = &ctx.config.rules;
        if !rules.defer_unproven || last == tip {
            return;
        }
        let eligible = |check: &&&TipCheck| {
            check.runnable
                && !check.is_build()
                && !rules.is_protected(check.check.as_str())
                && !regressions.contains(&check.check)
                && !self.reported.contains(&check.key)
        };
        if !failed.iter().any(|check| eligible(&check)) {
            return;
        }
        let proven = self.work.proven_checks(rules);
        let chosen: Vec<&TipCheck> = failed
            .iter()
            .filter(|check| eligible(check) && !proven.contains(&check.check))
            .copied()
            .collect();
        for check in chosen {
            let output = verdicts
                .get(&check.key)
                .and_then(|run| run.output.as_deref())
                .map(|output| tail(output, &self.own_outputs))
                .unwrap_or_default();
            let failure = LandingRegression {
                report: RegressionReport {
                    check: check.check.clone(),
                    first_bad: tip.clone(),
                    last_good: scope.last_good_for(check).unwrap_or(last).clone(),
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
            match ctx.hub.handoff_regression(&failure) {
                Ok(_) => {
                    self.reported.insert(check.key.clone());
                    regressions.insert(check.check.clone());
                }
                // The round's own search reports it instead.
                Err(error) => eprintln!(
                    "ignite: regression of {} not handed to the pool: {error}",
                    check.check
                ),
            }
        }
    }
}
