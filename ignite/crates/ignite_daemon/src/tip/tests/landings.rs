//! Landings that arrive faster than a round takes still let a tip get a verdict.

use ignite_store::hub::{self, tips};

use super::rounds::{connect_machine, in_family, running_hub, select};
use super::*;

/// On 2026-12-09 from 06:47 to 12:11 a landing arrived every 10 to 20 minutes, and macOS tip
/// rounds took 35 to 57 minutes. Each landing of a regression fix let newer `staging` replace
/// the candidate although no machine had seen it fail. Another machine's loop then selected
/// the newest tip, and the round on the candidate was stopped 15 minutes later. Six tips in a
/// row were superseded without a verdict. A fix landing now hands on only a candidate that has
/// failed, so the round on a candidate that passes finishes and moves `master`.
#[test]
fn a_tip_gets_a_verdict_while_fix_landings_arrive_faster_than_a_round() {
    let world = World::new();
    let (server, database, ctx) = running_hub(&world, "fix-landings");
    let peer = connect_machine(world.ctx("m-2"), &server, "windows", Os::Windows);
    let master = world.master();
    let tip = commit("bbbb000");
    world.land(&tip);
    world.git.set_not_ancestor(&tip, &master);
    select(&ctx, &tip);
    let families = ["first", "second", "third"];
    let newer = ["cccc000", "dddd000", "eeee000"].map(commit);
    world.work.set_checks(
        &tip,
        families
            .iter()
            .map(|family| in_family("a", family))
            .collect(),
    );
    for (family, landed) in families.iter().zip(&newer) {
        world.git.set_not_ancestor(landed, &master);
        world.work.set_checks(landed, Vec::new());
        let (clock, git, peer, work, database, landed) = (
            world.clock.clone(),
            world.git.clone(),
            peer.clone(),
            world.work.clone(),
            database.clone(),
            landed.clone(),
        );
        // Each family builds for 15 minutes, during which a regression fix lands and the peer's
        // tip loop looks for a newer candidate, as it does every turn.
        world.work.before_batches.lock().unwrap().insert(
            (*family).to_owned(),
            Arc::new(move || {
                clock.advance(15.0 * 60.0);
                git.set_tip("staging", landed.clone());
                let conn = hub::open(&database).unwrap();
                tips::allow_newer_candidate(&conn, landed.as_str()).unwrap();
                TipVerifier::new(work.clone(), "test")
                    .next_target(&peer)
                    .unwrap();
            }),
        );
    }

    let first = world.verifier().round_at(&ctx, &tip, Seq(0));
    let master_after_first = world.master();
    let second = world.verifier().round(&ctx, 0);
    server.stop();

    assert_eq!(first.unwrap(), TipOutcome::Verified);
    assert_eq!(master_after_first, tip);
    assert_eq!(
        second.unwrap(),
        Some((newer[2].clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), newer[2]);
}
