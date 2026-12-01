//! Moves master and records the verification that let it advance.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ignite_core::ids::{CheckName, Commit};
use ignite_core::protocol::hub::{ResultKey, TipState, TipVerified};
use ignite_core::traits::{Push, Result};

use super::{Listed, TipOutcome, TipSet, TipVerifier, Unlisted};
use crate::server::Context;

/// Open regressions positively confirmed absent by a successful authoritative listing at this
/// tip, excluding any family that had an unlisted entry or explicit deferral.
pub(super) fn regression_absences(
    regressions: &HashSet<CheckName>,
    unlisted: &[Unlisted],
    explicit_deferred: &BTreeSet<String>,
    authoritative_listings: &BTreeMap<String, BTreeSet<CheckName>>,
) -> Vec<CheckName> {
    let unlisted_families: HashSet<&str> =
        unlisted.iter().map(|entry| entry.family.as_str()).collect();
    let mut absences: Vec<CheckName> = regressions
        .iter()
        .filter(|check| {
            let family = check.family();
            !explicit_deferred.contains(family)
                && !unlisted_families.contains(family)
                && authoritative_listings
                    .get(family)
                    .is_some_and(|listed| !listed.contains(*check))
        })
        .cloned()
        .collect();
    absences.sort();
    absences
}

impl TipVerifier {
    pub(super) fn record_listing(&mut self, listing: &TipSet) {
        self.listed.extend(
            listing
                .checks
                .iter()
                .chain(&listing.off)
                .filter(|check| check.runnable)
                .map(|check| Listed {
                    family: check.family.clone(),
                    check: check.check.clone(),
                    portable: check.key.platform.is_none(),
                }),
        );
    }

    /// Moves `master` to a tip whose every check passed and records it as verified.
    pub(super) fn move_master(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        regression_passes: Vec<ResultKey>,
        regression_absences: Vec<CheckName>,
        failed_descendant: Option<&Commit>,
    ) -> Result<TipOutcome> {
        let repository = &ctx.config.repository;
        match ctx.git.push(&ctx.repo, tip, &repository.master)? {
            Push::Pushed { .. } => {}
            Push::Rejected { reason } => {
                // Another machine may have verified a later tip and moved `master` past this
                // one first. `master` then holds the tip already, so it is verified; reporting
                // it as stuck would hold up every landing that waits for its result.
                let moved_past = ctx
                    .git
                    .tip(&repository.master)
                    .and_then(|master| ctx.git.is_ancestor(tip, &master))
                    .unwrap_or(false);
                if !moved_past {
                    return Ok(self.master_stuck(ctx, tip, &reason));
                }
            }
        }
        self.record_verified(
            ctx,
            tip,
            regression_passes,
            regression_absences,
            failed_descendant,
        )
    }

    /// Reports once that `master` refused the tip, and waits on it.
    fn master_stuck(&mut self, ctx: &Context, tip: &Commit, reason: &str) -> TipOutcome {
        // Typically `master` holds a commit `staging` lacks, such as a push by hand.
        // Trying again gives the same answer, so the hub is told once.
        let name = CheckName::new("tip:move-master")
            .unwrap_or_else(|_| unreachable!("a family and a word make a check name"));
        let output = format!(
            "{} did not move to {tip}: {reason}",
            ctx.config.repository.master
        );
        self.report_stuck(ctx, tip, &name, None, &output);
        TipOutcome::Waiting {
            checks: vec![name],
            unrunnable: Vec::new(),
        }
    }

    /// Records `tip` as verified with the hub and clears the waiting state.
    pub(super) fn record_verified(
        &mut self,
        ctx: &Context,
        tip: &Commit,
        regression_passes: Vec<ResultKey>,
        regression_absences: Vec<CheckName>,
        failed_descendant: Option<&Commit>,
    ) -> Result<TipOutcome> {
        ctx.hub.tip_verified(&TipVerified {
            commit: tip.clone(),
            machine: ctx.machine.clone(),
            state: TipState::Verified,
            // A pass at an earlier landing cannot prove a descendant's regression fixed.
            regression_passes: Some(if failed_descendant.is_none() {
                regression_passes
            } else {
                Vec::new()
            }),
            regression_absences: Some(if failed_descendant.is_none() {
                regression_absences
            } else {
                Vec::new()
            }),
            failure: None,
            failed_descendant: failed_descendant.cloned(),
        })?;
        if failed_descendant.is_none() {
            self.waiting_since.clear();
            self.flagged.clear();
            self.deferred.clear();
        }
        Ok(TipOutcome::Verified)
    }
}
