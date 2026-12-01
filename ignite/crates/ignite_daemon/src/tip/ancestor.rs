//! Finds earlier landings that can advance master while a descendant still fails.

use std::collections::HashSet;

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::Outcome;
use ignite_core::tipround::TipCandidate;
use ignite_core::traits::{Error, Result};

use super::coverage::{Deferrals, Required, Scope, budget_after};
use super::round::require_running;
use super::{TipLanding, TipOutcome, TipVerifier, candidate, covered};
use crate::server::Context;

/// Rekeying the kept listings still costs a checkout and reads their inputs.
const LOOKBACK_LANDINGS: usize = 8;

impl TipVerifier {
    /// Landing ends in descending order, before the first landing that may have failed.
    fn ancestor_boundaries(
        &self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        culprits: &HashSet<Commit>,
    ) -> Result<Vec<Commit>> {
        if last == tip || !ctx.git.is_ancestor(last, tip)? {
            return Ok(Vec::new());
        }
        let landings = self.work.landings(ctx, last, tip)?;
        if landings.last().and_then(TipLanding::last) != Some(tip)
            || !culprits.iter().all(|culprit| {
                landings
                    .iter()
                    .any(|landing| landing.commits.contains(culprit))
            })
        {
            return Ok(Vec::new());
        }
        let before = landings
            .iter()
            .position(|landing| {
                landing
                    .commits
                    .iter()
                    .any(|c| c == tip || culprits.contains(c))
            })
            .unwrap_or(0);
        Ok(landings[..before]
            .iter()
            .filter_map(TipLanding::last)
            .rev()
            .cloned()
            .collect())
    }

    pub(super) fn recover_ancestor(
        &mut self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        blame: &super::culprit::BlameSummary,
        regressions: &HashSet<CheckName>,
    ) -> Result<Option<Commit>> {
        if !blame.complete {
            return Ok(None);
        }
        let boundaries = self.ancestor_boundaries(ctx, last, tip, &blame.culprits)?;
        let Some(newest) = boundaries.first() else {
            return Ok(None);
        };
        let promoted = self.promote_cached_ancestor(ctx, last, tip, regressions, &boundaries)?;
        if promoted.is_none() && blame.bounded {
            require_running()?;
            self.require_machine_on()?;
            let selected = ctx.hub.tip_candidate()?;
            if selected.as_ref().is_some_and(|current| {
                current.commit == *tip && current.retry_on_new_tip && current.fallback.is_none()
            }) && eligible(ctx, newest, tip)?
            {
                candidate::replace(
                    ctx,
                    selected,
                    TipCandidate::ancestor(newest.clone(), tip.clone()),
                )?;
            }
        }
        Ok(promoted)
    }

    fn promote_cached_ancestor(
        &mut self,
        ctx: &Context,
        last: &Commit,
        tip: &Commit,
        regressions: &HashSet<CheckName>,
        boundaries: &[Commit],
    ) -> Result<Option<Commit>> {
        let coverage = ctx.hub.tip_coverage()?;
        for candidate in boundaries.iter().take(LOOKBACK_LANDINGS) {
            require_running()?;
            let scope = Scope::new(ctx, self, last, candidate, &coverage)?;
            let Some(deferred) = self.cached_deferrals(ctx, candidate, &scope, regressions)? else {
                continue;
            };
            require_running()?;
            self.require_machine_on()?;
            // Another round may have reached this landing while we read its results. The
            // push itself still uses Git's fast-forward check if master moves again.
            let master = ctx.git.tip(&ctx.config.repository.master)?;
            if master == *candidate || !ctx.git.is_ancestor(&master, candidate)? {
                return Ok(None);
            }
            let staging = ctx.git.tip(&ctx.config.repository.staging)?;
            if !ctx.git.is_ancestor(candidate, &staging)? {
                continue;
            }
            scope.record_deferrals(ctx, &master, candidate, &deferred)?;
            // A pass before the failure is not proof that a reported regression was fixed.
            if self.move_master(ctx, candidate, Vec::new(), Vec::new(), Some(tip))?
                == TipOutcome::Verified
            {
                eprintln!("ignite: tip {tip} failed; master advanced to {candidate}");
                return Ok(Some(candidate.clone()));
            }
            return Ok(None);
        }
        Ok(None)
    }

    /// A failed earlier landing can only give way to one strictly before it, inside the
    /// original failed tip's range. A passing landing ends the search.
    pub(super) fn finish_fallback(
        &self,
        ctx: &Context,
        tip: &Commit,
        descendant: &Commit,
        failure: Option<&super::culprit::BlameSummary>,
    ) -> Result<()> {
        let Some(expected) = ctx.hub.tip_candidate()?.filter(|selected| {
            selected.commit == *tip && selected.failed_descendant() == Some(descendant)
        }) else {
            return Ok(());
        };
        require_running()?;
        self.require_machine_on()?;
        let mut replacement = TipCandidate::exhausted(descendant.clone());
        if let Some(blame) = failure {
            let master = ctx.git.tip(&ctx.config.repository.master)?;
            let boundaries = self.ancestor_boundaries(ctx, &master, tip, &blame.culprits)?;
            if let Some(older) = boundaries.first()
                && older != tip
                && ctx.git.is_ancestor(older, tip)?
                && eligible(ctx, older, descendant)?
            {
                replacement = TipCandidate::ancestor(older.clone(), descendant.clone());
            }
        }
        candidate::replace(ctx, Some(expected), replacement)?;
        Ok(())
    }

    fn cached_deferrals(
        &self,
        ctx: &Context,
        candidate: &Commit,
        scope: &Scope<'_>,
        regressions: &HashSet<CheckName>,
    ) -> Result<Option<Deferrals>> {
        let set = match self.work.cached_checks(ctx, candidate) {
            Ok(Some(set)) => set,
            Ok(None) => return Ok(None),
            Err(error) => {
                eprintln!("ignite: tip {candidate}: could not read kept listings: {error}");
                return Ok(None);
            }
        };
        let listing = set.listing;
        let Required {
            checks,
            cached,
            unlisted,
            mut deferred,
        } = scope.required(
            ctx,
            covered::drop_covered(
                listing.checks,
                &set.covered_by,
                regressions,
                Some(&listing.defer_platforms),
            ),
            listing.unlisted,
            &listing.defer_platforms,
        )?;
        if !unlisted.is_empty() {
            return Ok(None);
        }
        let pending: Vec<_> = checks
            .into_iter()
            .zip(cached)
            .filter(|(check, hit)| {
                !check.reuse
                    || !hit
                        .as_ref()
                        .is_some_and(|hit| matches!(hit.outcome, Outcome::Pass | Outcome::Flaky))
            })
            .collect();
        if pending.iter().any(|(check, hit)| {
            !check.reuse
                || check.is_build()
                || regressions.contains(&check.check)
                || check.key.platform.is_none()
                || hit.as_ref().is_some_and(|hit| hit.outcome == Outcome::Fail)
        }) {
            return Ok(None);
        }
        let after = budget_after(ctx, candidate, pending.iter().map(|(check, _)| check))?;
        for (check, _) in pending {
            let Some(os) = check.key.platform.filter(|_| after.contains(&check.key)) else {
                return Ok(None);
            };
            deferred.entry(os).or_default().push(check.check);
        }
        Ok(Some(deferred))
    }
}

/// Start or continue a fallback search while the bounded failure is still staging's tip.
/// Once selected, a round can finish across unrelated landings.
fn eligible(ctx: &Context, ancestor: &Commit, descendant: &Commit) -> Result<bool> {
    let repository = &ctx.config.repository;
    let staging = ctx.git.tip(&repository.staging)?;
    let master = ctx.git.tip(&repository.master)?;
    Ok(staging == *descendant
        && ancestor != descendant
        && ancestor != &master
        && ctx.git.is_ancestor(&master, ancestor)?
        && ctx.git.is_ancestor(ancestor, &staging)?)
}

/// Rechecks the shared selection and branch tips before a queued ancestor round runs or
/// publishes a branch. If another round already moved master here, it can record the verdict.
pub(super) fn fallback_replacement(
    ctx: &Context,
    tip: &Commit,
    descendant: &Commit,
) -> Result<Option<Commit>> {
    let staging = ctx.git.tip(&ctx.config.repository.staging)?;
    let selected = ctx.hub.tip_candidate()?.ok_or_else(|| {
        Error::Conflict("the earlier tip candidate is no longer selected".to_owned())
    })?;
    if selected.commit != *tip || selected.failed_descendant() != Some(descendant) {
        return Ok(Some(selected.commit));
    }
    let master = ctx.git.tip(&ctx.config.repository.master)?;
    if !ctx.git.is_ancestor(&master, tip)? {
        return Ok(Some(master));
    }
    Ok(((selected.retry_on_new_tip && staging != *descendant)
        || !ctx.git.is_ancestor(tip, &staging)?)
    .then_some(staging))
}
