//! A landing whose gate is still running when `staging` comes to hold a copy of its change ends
//! the gate and answers that there is nothing to land, and one whose change conflicts with the
//! new tip answers with the conflict; any other move of `staging` leaves the gate to finish.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ignite_core::protocol::client::Exit;

use super::{in_verdict_mode, world};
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
fn a_gate_held_open_ends_with_nothing_to_land_once_staging_holds_a_copy_of_the_change() {
    let world = in_verdict_mode(world());
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    let git = world.git.clone();
    let ended = Arc::new(AtomicBool::new(false));
    let saw = ended.clone();
    // The gate's check stays open until something stops it. Meanwhile another landing puts the
    // same change on staging.
    world.queue_hook(move || {
        git.land_other(&[("a.txt", "mine")]);
        let activity = steps::current().expect("the landing's activity");
        // Only a hang ends this wait without a stop.
        let stopped = activity.wait_stop_requested(Duration::from_secs(120));
        saw.store(stopped, Ordering::SeqCst);
    });

    let (activity, reply) = in_activity(|| world.land_as("tree-01", "local_a"));

    assert_eq!(reply.exit, Exit::Usage, "{}", reply.text);
    assert!(
        reply
            .text
            .contains("nothing to land: staging holds every commit"),
        "{}",
        reply.text
    );
    assert!(
        ended.load(Ordering::SeqCst),
        "the held check was never stopped"
    );
    // The landing's own stop is withdrawn, so the server keeps its reply.
    assert!(!activity.stop_requested());
    assert!(world.git.pushes().is_empty());
    assert!(world.landings().is_empty());
    assert_eq!(world.hub.holder("staging"), None);
}

#[test]
fn a_gate_runs_to_the_end_and_lands_when_staging_moves_with_another_change() {
    let world = in_verdict_mode(world());
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    let git = world.git.clone();
    world.queue_hook(move || git.land_other(&[("b.txt", "theirs")]));

    let (activity, reply) = in_activity(|| world.land_as("tree-01", "local_a"));

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(!activity.stop_requested());
    assert_eq!(world.git.pushes().len(), 1);
    assert_eq!(world.landings().len(), 1);
}

#[test]
fn a_gate_held_open_ends_with_the_conflict_once_staging_moves_to_a_conflicting_commit() {
    let world = in_verdict_mode(world());
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    let git = world.git.clone();
    world.queue_hook(move || {
        git.land_other(&[("a.txt", "theirs")]);
        git.repo.lock().unwrap().conflicts.insert(
            std::path::PathBuf::from("/ignite-test-trees/tree-01"),
            vec!["a.txt".to_owned()],
        );
        let activity = steps::current().expect("the landing's activity");
        assert!(activity.wait_stop_requested(Duration::from_secs(120)));
    });

    let (activity, reply) = in_activity(|| world.land_as("tree-01", "local_a"));

    assert_eq!(reply.exit, Exit::Conflict, "{}", reply.text);
    assert!(
        reply.text.contains("conflicts in 1 files") && reply.text.contains("a.txt"),
        "{}",
        reply.text
    );
    assert!(!activity.stop_requested());
    assert!(world.git.pushes().is_empty());
    assert!(world.landings().is_empty());
}
