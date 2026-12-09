//! Ending a landing's gate once `staging` holds the whole change.
//!
//! On 2026-12-08 a landing kept running a check for 28 minutes after another landing had put a
//! patch-equivalent commit on `staging`, and only its push loop then found nothing left to land.
//! Meanwhile the regression the change repaired stayed open and blocked other work.
//!
//! While a landing by verdict runs its gate, a thread reads the tip this checkout last fetched
//! ([`ignite_core::traits::Git::known_tip`]) every [`POLL`]. Each time the tip has moved, it
//! replays the change onto the new tip in Git's object database, which drops each commit that
//! becomes empty. When the replay leaves no commit, the change is already on `staging`: the
//! thread ends the gate's commands with [`crate::steps::Activity::stop_itself`], and the
//! landing answers that there is nothing to land. A replay that still holds changes, conflicts
//! or fails keeps the gate running, and a tip already replayed onto is not replayed again.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use ignite_core::ids::Commit;
use ignite_core::traits::Rebase;

use crate::server::Context;
use crate::steps::{self, Activity};

/// How often the gate's watcher reads the fetched tip. Reading it is cheap, and a replay runs
/// only after the tip moves. Tests poll quickly so that a held gate ends at once.
const POLL: Duration = if cfg!(test) {
    Duration::from_millis(1)
} else {
    Duration::from_secs(10)
};

/// Runs `gate` while watching `staging` for a tip that holds every change of `head`, the
/// ticket's commit in the repository at `repo`; `tip` is the tip the landing already replayed
/// onto. `None` when the watcher found such a tip and ended the gate. Work that no activity
/// runs, which cannot be stopped, runs `gate` unwatched.
pub(super) fn unless_staging_holds<T>(
    ctx: &Context,
    repo: &Path,
    head: &Commit,
    tip: &Commit,
    gate: impl FnOnce() -> T,
) -> Option<T> {
    let Some(activity) = steps::current() else {
        return Some(gate());
    };
    let found = AtomicBool::new(false);
    let (done, ended) = mpsc::channel::<()>();
    let (watched, flag) = (&*activity, &found);
    let result = thread::scope(|scope| {
        scope.spawn(move || watch(ctx, repo, head, tip.clone(), watched, flag, &ended));
        let result = gate();
        drop(done);
        result
    });
    // Someone else's stop that arrived meanwhile stays, and the landing answers as stopped.
    if found.load(Ordering::SeqCst) && activity.withdraw_own_stop() {
        return None;
    }
    Some(result)
}

/// The watcher: until `ended` says the gate is over, replays `head` onto each new tip and stops
/// `activity` when a replay is empty, recording that in `found`.
fn watch(
    ctx: &Context,
    repo: &Path,
    head: &Commit,
    mut seen: Commit,
    activity: &Activity,
    found: &AtomicBool,
    ended: &Receiver<()>,
) {
    let staging = &ctx.config.repository.staging;
    loop {
        if !matches!(ended.recv_timeout(POLL), Err(RecvTimeoutError::Timeout)) {
            return;
        }
        if activity.stop_requested() {
            return;
        }
        let Ok(now) = ctx.git.known_tip(staging) else {
            continue;
        };
        if now == seen {
            continue;
        }
        seen = now;
        let replay = ctx.git.replay(repo, head, &seen);
        if !matches!(&replay, Ok(Rebase::Clean { onto, head, .. }) if head == onto) {
            continue;
        }
        if activity.stop_itself() {
            found.store(true, Ordering::SeqCst);
            activity.set_step(&format!(
                "ending the gate: {staging} {} already holds this change",
                super::short(&seen)
            ));
        }
        return;
    }
}
