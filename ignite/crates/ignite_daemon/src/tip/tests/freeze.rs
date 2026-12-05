//! During a landings freeze, the selected repair needs the cores held by older checks.

use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
use ignite_core::time::SystemClock;
use ignite_core::traits::Clock;

use super::rounds::{in_family, running_hub, select};
use super::*;

#[test]
fn a_frozen_round_yields_to_the_selected_repair_without_waiting_for_grace() {
    let world = World::new();
    let (_server, database, ctx) = running_hub(&world, "frozen-repair");
    let tip = commit("bbbb000");
    let repair = commit("cccc000");
    world.land(&tip);
    world.git.set_not_ancestor(&tip, &world.master());
    select(&ctx, &tip);
    let first = in_family("a", "first");
    let second = in_family("b", "second");
    let repaired = in_family("c", "repaired");
    world.work.set_checks(&tip, vec![first, second]);
    world.work.set_checks(&repair, vec![repaired.clone()]);

    let now = SystemClock.now();
    let conn = ignite_store::hub::open(&database).unwrap();
    ignite_store::hub::emergency::impose(
        &conn,
        &Emergency {
            ticket: ticket("TFREE"),
            session: SessionId::new("ignite-upkeep").unwrap(),
            machine: ctx.machine.clone(),
            declared_at: now,
            renewed_at: now,
            scope: EmergencyScope::Landings,
            allowed: Vec::new(),
            until_master_holds: Some(now),
        },
    )
    .unwrap();

    let (next_ctx, git, next) = (ctx.clone(), world.git.clone(), repair.clone());
    world.work.before_batches.lock().unwrap().insert(
        "first".to_owned(),
        Arc::new(move || {
            git.set_tip("staging", next.clone());
            select(&next_ctx, &next);
        }),
    );

    let mut verifier = world.verifier();
    assert_eq!(
        verifier.verify(&ctx, &tip).unwrap(),
        TipOutcome::Superseded { by: repair.clone() }
    );
    assert_eq!(
        verifier.verify(&ctx, &repair).unwrap(),
        TipOutcome::Verified
    );
    let ran: Vec<_> = world
        .work
        .runs()
        .into_iter()
        .flat_map(|run| run.2)
        .collect();
    assert_eq!(ran, vec![repaired.check]);
    assert_eq!(world.master(), repair);
}
