//! Which tree a landing gates in when its ticket tree's recorded build is not the commit it
//! lands: after a land that failed in a landing tree, or after `ignite sync`.

use std::path::PathBuf;

use ignite_core::ids::{Commit, TreeId};
use ignite_core::protocol::client::Exit;

use super::{World, world_with_checks};
use crate::server::Verb;

const TICKET: &str = "/ignite-test-trees/tree-01";
const LANDING: &str = "/ignite-test-trees/landing-1";

/// A world with one check family reading `a.txt`, and a ticket in `tree-01` that edits it and
/// whose tree's recorded build is the commit returned.
fn world_built_at_branch() -> (World, Commit) {
    let world = world_with_checks(vec![("fa:a", vec!["a.txt"])]);
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    let built = checked_out(&world);
    record_build(&world, &built);
    (world, built)
}

fn checked_out(world: &World) -> Commit {
    world.git.repo.lock().unwrap().checked_out[&PathBuf::from(TICKET)].clone()
}

fn record_build(world: &World, built: &Commit) {
    let mut recorded = world.trees.ticket_built.lock().unwrap();
    recorded.insert(TreeId::new("tree-01").unwrap(), built.clone());
}

fn judged_in(world: &World) -> Vec<PathBuf> {
    let judged = world.gate.judged.lock().unwrap();
    judged.iter().map(|(tree, _)| tree.clone()).collect()
}

/// Something landed since the branch's base, so the first land gates in a landing tree, where
/// its check fails. The ticket tree stays at the rebased commit without building there.
fn fail_in_landing_tree(world: &World) {
    world.git.land_other(&[("c.txt", "before")]);
    world.gate.failing.lock().unwrap().insert("fa:a".to_owned());
    let failed = world.land_as("tree-01", "local_a");
    assert_eq!(failed.exit, Exit::CheckFailed, "{}", failed.text);
    assert_eq!(judged_in(world), [PathBuf::from(LANDING)]);
    world.gate.failing.lock().unwrap().clear();
}

#[test]
fn a_retry_after_a_land_failed_in_a_landing_tree_gates_in_that_landing_tree() {
    let (world, built) = world_built_at_branch();
    fail_in_landing_tree(&world);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(judged_in(&world)[1], PathBuf::from(LANDING));
    // Nothing landed since the first land's rebase, but the ticket tree's build is the
    // pre-rebase commit, so the landing measured it against the landing trees.
    assert_eq!(
        world.trees.measured.lock().unwrap().last(),
        Some(&Some(built))
    );
}

#[test]
fn a_land_after_sync_measures_the_ticket_tree_against_the_landing_trees() {
    let (world, built) = world_built_at_branch();
    world.git.land_other(&[("c.txt", "one")]);
    let req = world.request("sync", "tree-01", "local_a", &[]);
    let mut ctx = world.ctx.clone();
    ctx.session.clone_from(&req.session);
    ctx.tree = Some(TreeId::new("tree-01").unwrap());
    let sync = super::SyncVerb {
        landing: world.landing.clone(),
    };
    let synced = sync.run(&ctx, &req);
    assert_eq!(synced.exit, Exit::Success, "{}", synced.text);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(*world.trees.measured.lock().unwrap(), [Some(built)]);
    assert_eq!(judged_in(&world), [PathBuf::from(LANDING)]);
}

#[test]
fn a_ticket_tree_that_built_the_commit_it_lands_on_gates_without_measuring() {
    let (world, _) = world_built_at_branch();
    let onto = world.git.tip_now();
    record_build(&world, &onto);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(world.trees.measured.lock().unwrap().is_empty());
    assert!(world.trees.leased.lock().unwrap().is_empty());
    assert_eq!(judged_in(&world), [PathBuf::from(TICKET)]);
}

#[test]
fn a_landing_tree_freed_after_a_failed_gate_records_the_commit_it_gated() {
    let (world, _) = world_built_at_branch();

    fail_in_landing_tree(&world);

    let rebased = checked_out(&world);
    assert_eq!(
        *world.trees.freed.lock().unwrap(),
        [(TreeId::new("landing-1").unwrap(), Some(rebased))]
    );
}
