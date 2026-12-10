//! `[land] recheck_builds`: a replay past commits landed since the gated base runs the build
//! families the gate judged again, so two changes that each compile alone but not together are
//! refused before they reach staging.

use ignite_core::protocol::client::Exit;

use super::{World, base_of, in_verdict_mode, store_verdict, world};

/// The ticket's edit: as when a function gains an argument.
const NEW_SIGNATURE: &str = "fn with_commanders(a, b, c, d, e)";
/// What another landing adds meanwhile in a file the ticket never touched: a call with the old
/// arguments.
const OLD_CALL: &str = "with_commanders(a, b, c, d)";

/// A ticket that changed `a.txt` and holds a stored verdict on its base, the build family
/// `unit`, and `recheck_builds` on.
fn gated_ticket() -> World {
    let mut world = in_verdict_mode(world());
    world.ctx.config.land.recheck_builds = true;
    world.gate.builds.lock().unwrap().push("unit");
    world.hold("tree-01", "t.1", "local_a", &[("a.txt", NEW_SIGNATURE)]);
    store_verdict(&world, &base_of(&world));
    world
}

/// `unit:both` reads both files and does not compile where they hold `files`.
fn does_not_compile_with(world: &World, files: Vec<(&'static str, &'static str)>) {
    world
        .gate
        .unbuildable_with
        .lock()
        .unwrap()
        .push(("unit:both", files));
}

#[test]
fn a_replay_onto_a_commit_that_breaks_its_build_is_refused() {
    let world = gated_ticket();
    world.git.land_other(&[("b.txt", OLD_CALL)]);
    does_not_compile_with(&world, vec![("a.txt", NEW_SIGNATURE), ("b.txt", OLD_CALL)]);
    let tip = world.git.tip_now();

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    // The verdict was reused: no gate ran, only the replay's build family and the comparison.
    assert!(world.gate.judged.lock().unwrap().is_empty());
    let failures = &reply.json.as_ref().unwrap()["failures"];
    assert_eq!(failures.as_array().unwrap().len(), 1, "{}", reply.text);
    assert_eq!(failures[0]["check"], "unit:both");
    assert!(reply.text.contains("passes on staging"), "{}", reply.text);
    assert!(reply.text.contains("does not compile"), "{}", reply.text);
    assert_eq!(world.git.tip_now(), tip);
    assert!(world.git.pushes().is_empty());
    assert!(world.landings().is_empty());
}

#[test]
fn a_replay_that_still_compiles_lands_and_one_onto_its_base_runs_nothing() {
    for moved in [false, true] {
        let world = gated_ticket();
        if moved {
            world.git.land_other(&[("b.txt", "an unrelated edit")]);
        }

        let reply = world.land_as("tree-01", "local_a");

        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        assert_eq!(world.git.pushes().len(), 1);
        let runs = world.gate.checks_runs.lock().unwrap();
        if moved {
            assert!(
                reply.text.contains("the unit family passed"),
                "{}",
                reply.text
            );
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].1, ["unit:a", "unit:b", "unit:both", "unit:c"]);
        } else {
            assert!(runs.is_empty(), "{runs:?}");
        }
    }
}

#[test]
fn a_replay_lands_when_staging_does_not_compile_either() {
    let world = gated_ticket();
    world.git.land_other(&[("b.txt", OLD_CALL)]);
    does_not_compile_with(&world, vec![("b.txt", OLD_CALL)]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(
        reply.text.contains("unit:both does not compile on staging"),
        "{}",
        reply.text
    );
    assert_eq!(world.git.pushes().len(), 1);
}

#[test]
fn without_the_setting_a_replay_compiles_nothing() {
    let mut world = gated_ticket();
    world.ctx.config.land.recheck_builds = false;
    world.git.land_other(&[("b.txt", OLD_CALL)]);
    does_not_compile_with(&world, vec![("a.txt", NEW_SIGNATURE), ("b.txt", OLD_CALL)]);

    let reply = world.land_as("tree-01", "local_a");

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(world.gate.checks_runs.lock().unwrap().is_empty());
}
