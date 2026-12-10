//! A landing by verdict whose gate fails on its older base only on checks whose regressions the
//! hub records as fixed since that base rebases onto the tip without comparing them at the base,
//! which would build the base in a landing tree only to find the failures there.

use ignite_core::ids::Commit;
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::{CheckFix, FixOutcome, FixSource};

use super::super::World;
use super::{base_of, broken_b};

/// Records at the fake hub that a regression of `unit:both` first broken by `first_bad` was
/// fixed by `fixing`.
fn record_fix(world: &World, first_bad: &Commit, fixing: &Commit) {
    world.gate.fixes.lock().unwrap().push(CheckFix {
        check: "unit:both".parse().unwrap(),
        ticket: "tk.9".parse().unwrap(),
        at: world.ctx.clock.now(),
        outcome: FixOutcome::Product,
        source: FixSource::Regression,
        first_bad: Some(first_bad.clone()),
        fixing_commit: Some(fixing.clone()),
    });
}

#[test]
fn a_failure_whose_fix_landed_since_the_base_rebases_without_comparing_at_the_base() {
    let world = broken_b();
    world.git.land_other(&[("b.txt", "broken")]);
    let first_bad = world.git.tip_now();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    world.git.land_other(&[("b.txt", "fixed")]);
    let tip = world.git.tip_now();
    record_fix(&world, &first_bad, &tip);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(base_of(&world), tip);
    assert!(
        world.gate.checks_runs.lock().unwrap().is_empty(),
        "nothing should run at the old base: {:?}",
        world.gate.checks_runs.lock().unwrap()
    );
    assert_eq!(world.gate.passes.lock().unwrap().len(), 2);
    assert!(world.hub.hub.regressions().is_empty());
    assert_eq!(world.git.pushes().len(), 1);
}

/// A fix that the base already holds says nothing about why the check fails there, so the
/// landing compares the failure at the base as before.
#[test]
fn a_fix_the_base_already_holds_leaves_the_comparison_at_the_base() {
    let world = broken_b();
    world.git.land_other(&[("b.txt", "broken")]);
    let first_bad = world.git.tip_now();
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", "mine")]);
    world.git.land_other(&[("b.txt", "fixed")]);
    record_fix(&world, &first_bad, &first_bad);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    let runs = world.gate.checks_runs.lock().unwrap().clone();
    assert!(
        runs.iter()
            .any(|(_, ran)| ran.iter().any(|check| check == "unit:both")),
        "the failure should be compared at the base: {runs:?}"
    );
}
