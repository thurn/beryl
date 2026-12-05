//! A cloud landing whose push to the release ref is refused leaves its commit queued at the
//! hub, and a fleet machine publishes it once, after a retry if need be, and leaves a failed
//! verdict or an incompatible newer release alone.

use std::sync::atomic::Ordering;

use ignite_core::ids::{Commit, MachineId};
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::release_queue::ReleaseOutcome;

use super::release::{release_world, released};
use super::{World, world_with};
use crate::land::publish::publish_queued;

const CLOUD: &str = "cloud-cse_01AbCdEfGhIjKlMnOpQrStUv";

/// A world whose landings run as a cloud session's, with a release branch whose family is one
/// check over Ignite's source, and a remote that refuses this machine's pushes to it. The
/// release branch starts at the root commit, before anything lands.
fn cloud_world() -> World {
    as_cloud(release_world(
        vec![("rel:smoke", vec!["ignite/lib.rs"])],
        Vec::new(),
        Vec::new(),
    ))
}

/// `world` with its landings run as a cloud session's, as [`cloud_world`] describes.
fn as_cloud(mut world: World) -> World {
    world.ctx.machine = MachineId::new(CLOUD).unwrap();
    world.git.other_branch_denied.store(true, Ordering::SeqCst);
    let root = world.git.tip_now();
    world
        .git
        .repo
        .lock()
        .unwrap()
        .other_tips
        .insert("release".to_owned(), root);
    world
}

/// Lands a change to Ignite's source from the cloud and returns the landed commit.
fn land_from_cloud(world: &World) -> Commit {
    world.hold("tree-01", "t.1", "local_a", &[("ignite/lib.rs", "new")]);
    let reply = world.land_as("tree-01", "local_a");
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    world.git.tip_now()
}

/// Publishes the queue as a fleet machine whose identity may push the release ref.
fn publish_as_fleet(world: &World) -> usize {
    let mut ctx = world.ctx.clone();
    ctx.machine = MachineId::new("m-2").unwrap();
    publish_queued(&ctx).unwrap()
}

#[test]
fn a_refused_cloud_release_is_queued_and_a_fleet_machine_publishes_it_once() {
    let world = cloud_world();
    let landed = land_from_cloud(&world);

    // The landing stands, names its commit for the release, and says the hub queued it.
    let landings = world.landings();
    assert_eq!(landings[0].release.as_ref(), Some(&landed));
    let queued = world.hub.hub.queued_releases();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].commit, landed);
    assert!(released(&world).is_empty());
    // The cloud session's own daemon never publishes the queue.
    assert_eq!(publish_queued(&world.ctx).unwrap(), 0);

    world.git.other_branch_denied.store(false, Ordering::SeqCst);
    assert_eq!(publish_as_fleet(&world), 1);

    assert_eq!(released(&world), ["release"]);
    assert_eq!(world.git.repo.lock().unwrap().branch_pushes[0].1, landed);
    assert!(world.hub.hub.queued_releases().is_empty());
    let settled = world.hub.hub.settled_releases();
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].outcome, ReleaseOutcome::Published);
    assert_eq!(settled[0].machine.as_str(), "m-2");

    // Another turn of the loop, or another machine, finds nothing left to push.
    assert_eq!(publish_as_fleet(&world), 0);
    assert_eq!(released(&world).len(), 1);
}

#[test]
fn a_cloud_landing_says_its_refused_release_was_queued() {
    let world = cloud_world();
    world.hold("tree-01", "t.1", "local_a", &[("ignite/lib.rs", "new")]);
    let reply = world.land_as("tree-01", "local_a");
    assert!(
        reply
            .text
            .contains("403; the hub queued it for a fleet machine to publish"),
        "{}",
        reply.text
    );
}

#[test]
fn a_publication_that_fails_stays_queued_and_the_next_turn_publishes_it() {
    let world = cloud_world();
    let landed = land_from_cloud(&world);

    // The remote still refuses, as it would a machine without the right, or while it is down.
    assert_eq!(publish_as_fleet(&world), 0);
    assert_eq!(world.hub.hub.queued_releases().len(), 1);
    assert!(world.hub.hub.settled_releases().is_empty());

    // The next turn, here or after a restart, reads the same queue from the hub.
    world.git.other_branch_denied.store(false, Ordering::SeqCst);
    assert_eq!(publish_as_fleet(&world), 1);
    assert_eq!(world.git.repo.lock().unwrap().branch_pushes[0].1, landed);
    assert!(world.hub.hub.queued_releases().is_empty());
}

#[test]
fn a_failed_release_verdict_queues_nothing_to_publish() {
    // The gate runs only `unit:a`; the release family runs on its own and fails.
    let mut world = world_with(vec![("unit:a", vec!["a.txt"])], vec!["rel:smoke"]);
    let repository = &mut world.ctx.config.repository;
    repository.release = Some("release".to_owned());
    repository.release_family = Some("rel".to_owned());
    let world = as_cloud(world);
    world
        .gate
        .failing
        .lock()
        .unwrap()
        .insert("rel:smoke".to_owned());
    world.hold("tree-01", "t.1", "local_a", &[("ignite/lib.rs", "new")]);

    let reply = world.land_as("tree-01", "local_a");

    assert!(
        reply.text.contains("release  release not moved"),
        "{}",
        reply.text
    );
    assert_eq!(world.landings()[0].release, None);
    assert!(world.hub.hub.queued_releases().is_empty());
    world.git.other_branch_denied.store(false, Ordering::SeqCst);
    assert_eq!(publish_as_fleet(&world), 0);
    assert!(released(&world).is_empty());
}

#[test]
fn a_newer_divergent_release_is_left_alone_and_the_queued_commit_refused() {
    let world = cloud_world();
    land_from_cloud(&world);
    // Since the landing, someone pushed a commit to the release ref that the landed commit
    // neither contains nor holds the changes of.
    let side_tree = std::path::Path::new("/ignite-test-trees/side");
    world
        .git
        .start(side_tree, &[("ignite/other.rs", "by hand")]);
    let side = world.git.repo.lock().unwrap().checked_out[side_tree].clone();
    world
        .git
        .repo
        .lock()
        .unwrap()
        .other_tips
        .insert("release".to_owned(), side.clone());
    world.git.other_branch_denied.store(false, Ordering::SeqCst);
    world
        .git
        .other_branch_rejected
        .store(true, Ordering::SeqCst);

    assert_eq!(publish_as_fleet(&world), 1);

    let repo = world.git.repo.lock().unwrap();
    assert!(repo.branch_pushes.is_empty());
    assert!(repo.replaces.is_empty());
    assert_eq!(repo.other_tips["release"], side);
    drop(repo);
    assert!(world.hub.hub.queued_releases().is_empty());
    let settled = world.hub.hub.settled_releases();
    assert!(
        matches!(&settled[0].outcome, ReleaseOutcome::Refused { reason } if reason.contains("whose changes")),
        "{settled:?}"
    );
}
