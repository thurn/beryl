//! Ending a landing's gate early when the moved `staging` tip settles the landing already.
//!
//! On 2026-12-08 a landing kept running a check for 28 minutes after another landing had put a
//! patch-equivalent commit on `staging`, and only its push loop then found nothing left to land.
//! Meanwhile the regression the change repaired stayed open and blocked other work.
//!
//! From 2026-12-08 to 2026-12-09, ten landings on two machines ran about 140 T instructions of
//! gate and then stopped at `conflict rebasing onto staging`. About 81 T of that ran after the
//! commit that caused the conflict had landed: the landing rebased, gated, and only looked at the
//! tip again once the gate had passed. Each worker then resolved the conflict and gated again.
//!
//! While a landing runs its gate, a thread reads the `staging` tip every [`POLL`], from the
//! remote every [`FETCH_EVERY`] reads and from this checkout's last fetch
//! ([`ignite_core::traits::Git::known_tip`]) in between. Each time the tip has moved, it replays
//! the change onto the new tip in Git's object database (`git merge-tree`, no checkout), which
//! drops each commit that becomes empty. Two results end the gate's commands with
//! [`crate::steps::Activity::stop_itself`], so the families not started never start and what
//! already passed stays in the result cache:
//!
//! - The replay leaves no commit: the change is already on `staging`, and the landing answers
//!   that there is nothing to land.
//! - The replay conflicts: the landing answers with the conflict, as its own rebase would after
//!   the gate.
//!
//! A replay that still holds changes or fails keeps the gate running, and a tip already replayed
//! onto is not replayed again.

use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use ignite_core::ids::Commit;
use ignite_core::traits::Rebase;

use super::Stop;
use super::replies::{conflict, nothing_to_land};
use crate::server::Context;
use crate::steps::{self, Activity};

/// How often the gate's watcher reads the tip. Reading the fetched tip is cheap, and a replay
/// runs only after the tip moves. Tests poll quickly so that a held gate ends at once.
const POLL: Duration = if cfg!(test) {
    Duration::from_millis(1)
} else {
    Duration::from_secs(10)
};

/// Every this many reads, the watcher fetches the tip from the remote (every 30 s), so a commit
/// that another machine landed is seen even when nothing on this machine fetches meanwhile.
const FETCH_EVERY: u32 = 3;

/// Why the watcher ended a gate.
#[derive(Debug)]
pub(super) enum Settled {
    /// `staging` holds every change of the landing.
    Holds,
    /// The landing's commits conflict with `tip` in `files`.
    Conflicts { tip: Commit, files: Vec<String> },
}

impl Settled {
    /// The landing's reply: the same as a rebase that finds the change on `staging` or
    /// conflicts.
    #[allow(clippy::unnecessary_box_returns)]
    pub(super) fn reply(self, ctx: &Context) -> Stop {
        match self {
            Settled::Holds => nothing_to_land(&ctx.config.repository.staging),
            Settled::Conflicts { tip, files } => conflict(ctx, &tip, &files),
        }
    }
}

/// Runs `gate` while watching `staging` for a tip that holds every change of `head`, the
/// landing's commit in the repository at `repo`, or that `head` conflicts with; `tip` is the tip
/// the landing already rebased onto. `Err` when the watcher found such a tip and ended the gate.
/// Work that no activity runs, which cannot be stopped, runs `gate` unwatched.
pub(super) fn unless_settled<T>(
    ctx: &Context,
    repo: &Path,
    head: &Commit,
    tip: &Commit,
    gate: impl FnOnce() -> T,
) -> Result<T, Settled> {
    let Some(activity) = steps::current() else {
        return Ok(gate());
    };
    let found = Mutex::new(None);
    let (done, ended) = mpsc::channel::<()>();
    let (watched, slot) = (&*activity, &found);
    let result = thread::scope(|scope| {
        scope.spawn(move || watch(ctx, repo, head, tip.clone(), watched, slot, &ended));
        let result = gate();
        drop(done);
        result
    });
    let found = found
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Someone else's stop that arrived meanwhile stays, and the landing answers as stopped.
    match found {
        Some(settled) if activity.withdraw_own_stop() => Err(settled),
        _ => Ok(result),
    }
}

/// The watcher: until `ended` says the gate is over, replays `head` onto each new tip, and stops
/// `activity` when a replay is empty or conflicts, recording why in `found`.
fn watch(
    ctx: &Context,
    repo: &Path,
    head: &Commit,
    mut seen: Commit,
    activity: &Activity,
    found: &Mutex<Option<Settled>>,
    ended: &Receiver<()>,
) {
    let staging = &ctx.config.repository.staging;
    let fetch_every = if cfg!(test) { 1 } else { FETCH_EVERY };
    let mut reads = 0;
    loop {
        if !matches!(ended.recv_timeout(POLL), Err(RecvTimeoutError::Timeout)) {
            return;
        }
        if activity.stop_requested() {
            return;
        }
        reads += 1;
        let now = if reads % fetch_every == 0 {
            ctx.git.tip(staging)
        } else {
            ctx.git.known_tip(staging)
        };
        let Ok(now) = now else {
            continue;
        };
        if now == seen {
            continue;
        }
        seen = now;
        let (settled, why) = match ctx.git.replay(repo, head, &seen) {
            Ok(Rebase::Clean { onto, head, .. }) if head == onto => {
                (Settled::Holds, "already holds this change")
            }
            Ok(Rebase::Conflict { files }) => (
                Settled::Conflicts {
                    tip: seen.clone(),
                    files,
                },
                "conflicts with this change",
            ),
            Ok(Rebase::Clean { .. }) | Err(_) => continue,
        };
        if activity.stop_itself() {
            *found
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(settled);
            activity.set_step(&format!(
                "ending the gate: {staging} {} {why}",
                super::short(&seen)
            ));
        }
        return;
    }
}
