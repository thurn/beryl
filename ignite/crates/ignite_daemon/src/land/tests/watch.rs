//! A strict landing whose gate is still running when `staging` moves to a commit the landing
//! conflicts with ends the gate and answers with the conflict, instead of finishing the gate and
//! finding the conflict at its next rebase. A tip that the change still rebases onto cleanly
//! leaves the gate to finish.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ignite_core::protocol::client::Exit;

use super::world;
use crate::steps::{self, Kind, Work};

/// Runs `land` inside a landing's activity, as the server does, and returns the activity with
/// what `land` returned.
fn in_activity<T>(land: impl FnOnce() -> T) -> (Arc<steps::Activity>, T) {
    let activity = steps::global().begin(Kind::Verb("land".to_owned()), Work::default());
    let entered = activity.enter();
    let result = land();
    drop(entered);
    (activity, result)
}

#[test]
fn a_gate_held_open_ends_with_the_conflict_once_staging_moves_to_a_conflicting_commit() {
    let world = world();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    let git = world.git.clone();
    let ended = Arc::new(AtomicBool::new(false));
    let saw = ended.clone();
    // The gate's first family stays open until something stops it. Meanwhile another landing
    // puts a commit on staging that the ticket's change conflicts with.
    world.queue_hook(move || {
        git.land_other(&[("a.txt", "theirs")]);
        git.repo.lock().unwrap().conflicts.insert(
            PathBuf::from("/ignite-test-trees/tree-01"),
            vec!["a.txt".to_owned()],
        );
        let activity = steps::current().expect("the landing's activity");
        // Only a hang ends this wait without a stop.
        let stopped = activity.wait_stop_requested(Duration::from_secs(120));
        saw.store(stopped, Ordering::SeqCst);
    });
    let rebased_onto = world.git.tip_now();

    let (activity, reply) = in_activity(|| world.land_as("tree-01", "local_a"));

    assert_eq!(reply.exit, Exit::Conflict, "{}", reply.text);
    // The reply names the tip the other landing moved staging to.
    let tip = world.git.tip_now();
    assert_ne!(tip, rebased_onto);
    assert!(
        reply.text.contains(&format!(
            "rebasing onto staging {} conflicts in 1 files",
            &tip.as_str()[..7]
        )),
        "{}",
        reply.text
    );
    assert!(reply.text.contains("a.txt"), "{}", reply.text);
    assert!(
        reply
            .text
            .contains("git rebase origin/staging, resolve them, git rebase --continue"),
        "{}",
        reply.text
    );
    assert!(
        ended.load(Ordering::SeqCst),
        "the held family was never stopped"
    );
    // No check of the gate started after the stop, and the gate ran only once.
    assert_eq!(
        *world.gate.passes.lock().unwrap(),
        vec![Vec::<String>::new()]
    );
    // The landing's own stop is withdrawn, so the server keeps its reply.
    assert!(!activity.stop_requested());
    assert!(world.git.pushes().is_empty());
    assert!(world.landings().is_empty());
    assert_eq!(world.hub.holder("staging"), None);
}

#[test]
fn a_gate_runs_to_the_end_and_lands_when_staging_moves_with_a_change_that_rebases_cleanly() {
    let world = world();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    let git = world.git.clone();
    world.queue_hook(move || git.land_other(&[("b.txt", "theirs")]));

    let (activity, reply) = in_activity(|| world.land_as("tree-01", "local_a"));

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(!activity.stop_requested());
    assert_eq!(world.git.pushes().len(), 1);
    assert_eq!(world.landings().len(), 1);
}
