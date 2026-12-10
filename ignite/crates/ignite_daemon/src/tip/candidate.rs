//! Automatic tip rounds use the same candidate until it is promoted or a newer landing may
//! fix a blocker. This lets required native checks meet at one commit during active landings.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use ignite_core::ids::Commit;
use ignite_core::protocol::emergency::EmergencyScope;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{TipCandidate, TipCandidateUpdate};
use ignite_core::traits::Result;

use super::TipVerifier;
use crate::server::Context;

impl TipVerifier {
    /// Selects the round's target before starting work. The hub compares against the
    /// selection we read so simultaneous starts agree even when their staging fetches differ.
    pub(super) fn next_candidate(&self, ctx: &Context) -> Result<Option<TipCandidate>> {
        if self.machine_is_off() {
            return Ok(None);
        }
        let repository = &ctx.config.repository;
        loop {
            let selected = ctx.hub.tip_candidate()?;
            let staging = ctx.git.tip(&repository.staging)?;
            let mut replacement = TipCandidate::staging(staging.clone());
            if let Some(candidate) = &selected {
                if let Some(descendant) = candidate.failed_descendant() {
                    let master = ctx.git.tip(&repository.master)?;
                    if !(candidate.retry_on_new_tip && staging != *descendant)
                        && ctx.git.is_ancestor(&candidate.commit, &staging)?
                        && ctx.git.is_ancestor(&master, &candidate.commit)?
                    {
                        return Ok(self.due(ctx, &candidate.commit).then(|| candidate.clone()));
                    }
                    if staging == *descendant {
                        replacement = TipCandidate::exhausted(descendant.clone());
                    }
                } else {
                    if candidate.commit == staging {
                        return Ok(self.due(ctx, &staging).then(|| candidate.clone()));
                    }
                    if !candidate.retry_on_new_tip
                        && ctx.git.is_ancestor(&candidate.commit, &staging)?
                    {
                        let master = ctx.git.tip(&repository.master)?;
                        if master != candidate.commit
                            && ctx.git.is_ancestor(&master, &candidate.commit)?
                        {
                            return Ok(self.due(ctx, &candidate.commit).then(|| candidate.clone()));
                        }
                    }
                }
            }
            let due = self.due(ctx, &staging);
            if !due
                && selected
                    .as_ref()
                    .and_then(TipCandidate::failed_descendant)
                    .is_none()
            {
                return Ok(None);
            }
            // Only a newer staging tip supersedes the selection. A return to the failed tip
            // after its earlier landings settled is still that tip's own search.
            let superseding = replacement.fallback.is_none();
            if update(ctx, selected, replacement.clone(), superseding)? {
                return Ok(due.then_some(replacement));
            }
        }
    }

    #[cfg(test)]
    pub(super) fn next_target(&self, ctx: &Context) -> Result<Option<Commit>> {
        Ok(self.next_candidate(ctx)?.map(|candidate| candidate.commit))
    }
}

/// A different commit selected by the hub ends the round. A retry flag, absent selection,
/// or failed read leaves the round free to continue.
pub(super) fn replacement(ctx: &Context, tip: &Commit) -> Option<Commit> {
    let candidate = ctx.hub.tip_candidate().ok()??;
    (candidate.commit != *tip).then_some(candidate.commit)
}

/// How long a round running its own checks before `master` moves may continue after the hub
/// selects a different candidate. Long enough for fresh rounds to finish short checks and
/// report failures during rapid candidate churn, and short enough that a slow round on a
/// dead or reverted commit does not starve the newer candidate or hit `TIP_STALLS_AFTER`.
pub(crate) const CHECKING_GRACE_S: f64 = 900.0;

/// Whether `commit` is a revert commit (from an automatic round revert or a manual git revert).
fn is_revert(ctx: &Context, commit: &Commit) -> bool {
    ctx.git.subject(&ctx.repo, commit).is_ok_and(|subject| {
        subject.starts_with(super::revert::REVERT_PREFIX) || subject.starts_with("Revert ")
    })
}

/// The grace deadline for a particular replacement of a checking round's target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ReplacementGrace {
    pub by: Commit,
    pub deadline: Timestamp,
}

/// Whether a checking round whose target has been replaced by `by` should stop: either `by` is
/// a revert, upkeep has frozen landings until `master` catches up, or the round has been
/// replaced for at least [`CHECKING_GRACE_S`]. A newly observed replacement gets its own
/// deadline.
pub(super) fn checking_superseded(
    ctx: &Context,
    by: &Commit,
    grace: &mut Option<ReplacementGrace>,
) -> bool {
    if is_revert(ctx, by) {
        return true;
    }
    let now = ctx.clock.now();
    let deadline = match grace {
        Some(grace) if grace.by == *by => grace.deadline,
        _ => {
            let deadline = now.plus_seconds(CHECKING_GRACE_S);
            *grace = Some(ReplacementGrace {
                by: by.clone(),
                deadline,
            });
            deadline
        }
    };
    now >= deadline
        || ctx.hub.emergency_in_force().is_ok_and(|emergency| {
            emergency.is_some_and(|emergency| {
                emergency.scope == EmergencyScope::Landings
                    && emergency.until_master_holds.is_some()
            })
        })
}

/// The newer candidate that ends a round's own checks before they finish: once `master` has
/// reached `tip`, once a revert commit has replaced `tip`, once upkeep has frozen landings
/// until `master` catches up, or once `tip` has been replaced by a newer candidate for at least
/// [`CHECKING_GRACE_S`].
///
/// A fresh replacement alone does not end them immediately. The hub replaces a candidate as
/// soon as any machine reports a required failure at it, so that a newer landing can bring the
/// fix. On 2026-11-25 a Windows-only lint failed at every tip from 14:21 to 20:50, and every
/// landing in that time replaced the candidate within minutes and ended the other machines'
/// rounds before they ran their checks: 84 rounds between 15:40 and 21:50 ran about 5,000
/// checks between them, against some 24,000 in one full round. Breakages that landed meanwhile
/// went unseen and were found one at a time after the lint stopped failing, and the last of
/// them was reverted at 22:14, 1 h 40 min after it landed. Giving a checking round a bounded
/// grace window lets fresh rounds finish short checks and report failures at `tip`, while
/// preventing a slow round on a dead or reverted commit from running for hours and starving
/// the newer candidate. During a landings freeze, ordinary landings already wait and checking
/// rounds would spend the grace window on older commits while repairs wait to be verified.
/// A round with a failure of its own stops starting other families, finishes the family that
/// failed, and goes on to its verdict and culprit search (see `families`).
pub(super) fn ends_checks(
    ctx: &Context,
    tip: &Commit,
    grace: &Mutex<Option<ReplacementGrace>>,
) -> Option<Commit> {
    let mut grace = grace.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(by) = replacement(ctx, tip) else {
        *grace = None;
        return None;
    };
    if super::round::master_reached(ctx, tip).is_some() || checking_superseded(ctx, &by, &mut grace)
    {
        return Some(by);
    }
    None
}

/// Lets a later staging tip try all required checks when this tip has a failed or blocked
/// check. If another round has already selected a different tip, leave that selection alone.
pub(super) fn allow_newer(ctx: &Context, current: TipCandidate) -> Result<()> {
    replace(
        ctx,
        Some(current.clone()),
        TipCandidate {
            retry_on_new_tip: true,
            ..current
        },
    )?;
    Ok(())
}

/// Moves the shared candidate forward to `target` when it is absent or a strict ancestor of
/// `target`, so rounds do not spend time on commits before a revert or proven fix. Leaves a
/// candidate that is already at `target` or not an ancestor of `target` alone. A passing
/// probe at the failed descendant does not end its ancestor's round.
pub(super) fn advance_to(ctx: &Context, target: &Commit) -> Result<()> {
    loop {
        let current = ctx.hub.tip_candidate()?;
        if let Some(candidate) = &current
            && (candidate.commit == *target
                || candidate.failed_descendant() == Some(target)
                || !ctx.git.is_ancestor(&candidate.commit, target)?)
        {
            return Ok(());
        }
        if replace(ctx, current, TipCandidate::staging(target.clone()))? {
            return Ok(());
        }
    }
}

/// Like [`advance_to`], logging any error instead of failing the caller's revert or blame step.
pub(super) fn advance_to_best_effort(ctx: &Context, target: &Commit) {
    if let Err(error) = advance_to(ctx, target) {
        eprintln!("ignite: could not advance tip candidate to {target}: {error}");
    }
}

/// Replaces the candidate if it is still `expected`. The round on `expected` calls this to
/// move the candidate itself, so the hub files none of `expected`'s failures for it.
pub(super) fn replace(
    ctx: &Context,
    expected: Option<TipCandidate>,
    replacement: TipCandidate,
) -> Result<bool> {
    update(ctx, expected, replacement, false)
}

/// Replaces the candidate if it is still `expected`. `superseding` says that a new round
/// replaces it with a newer staging tip (see [`TipCandidateUpdate::superseding`]).
fn update(
    ctx: &Context,
    expected: Option<TipCandidate>,
    replacement: TipCandidate,
    superseding: bool,
) -> Result<bool> {
    ctx.hub.update_tip_candidate(&TipCandidateUpdate {
        expected,
        replacement,
        superseding,
    })
}
