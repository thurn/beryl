//! Publishing a landed commit to the release ref, by the landing itself
//! ([`super::Landing::move_release`]) and by a fleet machine for a cloud landing whose own push
//! was refused ([`publish_queued`]).
//!
//! On 2026-12-04 and 2026-12-05 two cloud landings changed Ignite's source, passed the release
//! family and reached `staging`, but the remote answered their push to the release ref with
//! HTTP 403: a cloud container's Git identity may push `staging` and not the release ref. The
//! failure reached only the landing's `release` line, so daemons ran the old release until a
//! fleet landing of Ignite's source moved the ref past both, 24 minutes later the first time.
//!
//! Now a landing whose verdict passed names its commit in its `Landed` message, and the hub
//! queues the commit for a cloud landing in the same transaction that records it (see
//! `ignite_core::protocol::hub::release_queue`). Each fleet daemon's main loop asks the hub for
//! the queue and publishes each commit, oldest landing first, with the rules a landing uses:
//!
//! - A commit the release ref already holds is settled as published, with no push. That makes
//!   a retry, a restarted daemon or a second machine harmless, and covers a cloud landing whose
//!   own push did succeed.
//! - A commit no longer on `staging` is refused: it is not the commit that landed.
//! - Otherwise the commit is pushed as a fast-forward. When the release ref holds a commit the
//!   queued commit does not contain, the push goes over it with `--force-with-lease` only if
//!   the queued commit holds that commit's changes to Ignite's source; if not, the newer release
//!   stays and the queued commit is refused.
//! - A push or `git` call that fails for any other reason, such as an unreachable remote, leaves
//!   the commit queued for the next turn of the loop.

use std::path::Path;

use ignite_core::config::CLOUD_MACHINE_PREFIX;
use ignite_core::ids::Commit;
use ignite_core::protocol::hub::release_queue::{
    PendingReleasesAsk, ReleaseOutcome, ReleaseSettled,
};
use ignite_core::traits::{Git, Push, Result};

use super::short;
use crate::server::Context;
use crate::update::SOURCE;

/// How publishing one commit to the release ref ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Published {
    /// The release ref moved to the commit.
    Moved,
    /// The release ref already held the commit, or a commit that contains it.
    Held,
    /// The commit may never be published there; the release ref was left alone.
    Refused(String),
    /// The push or a `git` call failed; trying again later may succeed.
    Failed(String),
}

/// Pushes `commit` from the repository at `repo` to the release ref `branch` (see the module
/// documentation for the rules).
pub(crate) fn publish(git: &dyn Git, repo: &Path, commit: &Commit, branch: &str) -> Published {
    match git.push(repo, commit, branch) {
        Ok(Push::Pushed { .. }) => Published::Moved,
        Ok(Push::Rejected { reason }) => replace(git, repo, commit, branch, &reason),
        Err(error) => Published::Failed(error.to_string()),
    }
}

/// Moves the release ref to `commit` over a commit it does not contain, when `commit` holds
/// that commit's changes to Ignite's source; the fast-forward push was refused for `refused`.
/// That is the state a commit pushed to the release ref by hand leaves: its landing rebases
/// it, and the release ref holds the copy from before the rebase.
fn replace(git: &dyn Git, repo: &Path, commit: &Commit, branch: &str, refused: &str) -> Published {
    let held = match git.tip(branch) {
        Ok(held) => held,
        Err(error) => return Published::Failed(format!("{refused}; {error}")),
    };
    match git.is_ancestor(commit, &held) {
        Ok(true) => return Published::Held,
        Ok(false) => {}
        Err(error) => return Published::Failed(format!("{refused}; {error}")),
    }
    match git.holds_changes(commit, &held, SOURCE) {
        Ok(true) => {}
        Ok(false) => {
            return Published::Refused(format!(
                "it holds {}, whose changes to {SOURCE}/ the landing lacks",
                short(&held)
            ));
        }
        Err(error) => return Published::Failed(format!("{refused}; {error}")),
    }
    match git.replace(repo, commit, branch, &held) {
        Ok(Push::Pushed { .. }) => Published::Moved,
        Ok(Push::Rejected { reason }) => Published::Failed(reason),
        Err(error) => Published::Failed(error.to_string()),
    }
}

/// Whether this daemon is a cloud session's, whose landing the hub queues for a fleet machine.
pub(crate) fn is_cloud(ctx: &Context) -> bool {
    ctx.machine.as_str().starts_with(CLOUD_MACHINE_PREFIX)
}

/// Publishes every commit the hub has queued for the release ref, and tells the hub how each
/// ended (see the module documentation). Returns how many it settled. A machine of a
/// repository with no release ref, and a cloud session's daemon, do nothing.
pub fn publish_queued(ctx: &Context) -> Result<usize> {
    let Some(branch) = ctx.config.repository.release.as_deref() else {
        return Ok(0);
    };
    if is_cloud(ctx) {
        return Ok(0);
    }
    let ask = PendingReleasesAsk {
        machine: ctx.machine.clone(),
    };
    let queue = ctx.hub.pending_releases(&ask)?;
    if queue.pending.is_empty() {
        return Ok(0);
    }
    let staging_branch = &ctx.config.repository.staging;
    let staging = ctx.git.tip(staging_branch)?;
    ctx.git.fetch_commit(&staging)?;
    let mut settled = 0;
    for queued in queue.pending {
        let Some(outcome) = settle(ctx, branch, staging_branch, &staging, &queued.commit) else {
            continue;
        };
        let report = ReleaseSettled {
            machine: ctx.machine.clone(),
            ticket: queued.ticket,
            commit: queued.commit,
            outcome,
        };
        ctx.hub.release_settled(&report)?;
        settled += 1;
    }
    Ok(settled)
}

/// How the queued `commit` ends, or `None` to leave it queued for a later turn.
fn settle(
    ctx: &Context,
    branch: &str,
    staging_branch: &str,
    staging: &Commit,
    commit: &Commit,
) -> Option<ReleaseOutcome> {
    let later = |why: &str| {
        eprintln!("ignite: the queued release {} waits: {why}", short(commit));
        None
    };
    if let Err(error) = ctx.git.fetch_commit(commit) {
        return later(&error.to_string());
    }
    match ctx.git.is_ancestor(commit, staging) {
        Ok(true) => {}
        Ok(false) => {
            return Some(ReleaseOutcome::Refused {
                reason: format!("it is not on {staging_branch} at {}", short(staging)),
            });
        }
        Err(error) => return later(&error.to_string()),
    }
    match publish(ctx.git.as_ref(), &ctx.repo, commit, branch) {
        Published::Moved => {
            eprintln!(
                "ignite: published the queued release: {}",
                crate::deploy::moved(branch, commit)
            );
            Some(ReleaseOutcome::Published)
        }
        Published::Held => Some(ReleaseOutcome::Published),
        Published::Refused(reason) => {
            eprintln!(
                "ignite: the queued release {} is refused: {reason}",
                short(commit)
            );
            Some(ReleaseOutcome::Refused { reason })
        }
        Published::Failed(why) => later(&why),
    }
}
