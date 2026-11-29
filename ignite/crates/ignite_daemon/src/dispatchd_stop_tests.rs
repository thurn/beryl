//! `ignite pool stop`: ending one worker without its help, here or on another machine.

use ignite_core::ids::{MachineId, TicketId};
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::hub::{HeartbeatReply, ReleaseCause};
use ignite_core::protocol::tickets::Operation;
use ignite_core::time::Timestamp;

use super::cli_tests::cli;
use super::tests::{Rig, detail, lock, rig, session, ticket_id};
use super::{Host, SessionCommand};
use crate::server::Verb as _;

const WORKER: &str = "cli-claude-00000001";

fn released(rig: &Rig) -> Vec<TicketId> {
    lock(&rig.host.releases)
        .iter()
        .map(|(_, ticket)| ticket.clone())
        .collect()
}

fn reply_with(stops: Vec<StopOrder>) -> HeartbeatReply {
    HeartbeatReply {
        hub_version: "test".to_owned(),
        emergency: None,
        paused_everywhere: false,
        paused_except_master: false,
        fleet: None,
        reconciled: Vec::new(),
        build_tickets: None,
        shed: None,
        stops,
        actions: Vec::new(),
    }
}

#[test]
fn stopping_a_worker_ends_its_process_saves_its_work_and_reopens_the_ticket() {
    let rig = rig(&[]);
    let pool = cli(&rig, 8);
    rig.hold(WORKER, "T.1");
    rig.hold("cli-claude-00000002", "T.2");
    lock(&rig.host.commands).insert(
        session(WORKER),
        SessionCommand {
            command: "wait L-17".to_owned(),
            since: Timestamp::from_millis(super::tests::START),
            running: true,
        },
    );

    let reply = rig.pool(&["stop", "T.1", "-m", "started on the wrong model"], None);

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("its work is saved"), "{}", reply.text);
    assert_eq!(released(&rig), [ticket_id("T.1")], "only that worker");
    assert_eq!(pool.retired(), [session(WORKER)], "its process ends");
    assert_eq!(
        *lock(&rig.host.stopped),
        [session(WORKER)],
        "its verbs stop"
    );
    assert!(
        lock(&rig.host.interrupts)
            .iter()
            .any(|(s, text)| *s == session(WORKER) && text.contains("stopped")),
        "its `ignite wait` ends"
    );
    assert!(lock(&rig.host.unsaved).is_empty(), "its work is saved");
    let reasons = lock(&rig.host.release_reasons).clone();
    let [(reason, cause)] = reasons.as_slice() else {
        panic!("one release, found {reasons:?}");
    };
    assert_eq!(
        *cause,
        ReleaseCause::Stopped,
        "not counted against the ticket"
    );
    assert!(
        reason.contains("Stopped by the operator: started on the wrong model."),
        "the comment says who stopped it and why: {reason}"
    );
    let dones = rig.hub.shed_dones();
    assert!(
        dones.len() == 1
            && dones[0].summary.contains(WORKER)
            && dones[0].summary.contains("by the operator"),
        "the stop is in the fleet's recent changes: {dones:?}"
    );
}

#[test]
fn discarding_releases_without_saving_and_park_sets_the_allocation_to_zero() {
    let rig = rig(&[]);
    let _pool = cli(&rig, 8);
    rig.hold(WORKER, "T.1");
    rig.hub
        .insert_ticket(detail("T.1", "in_progress", Some(WORKER), &[], ""));

    let reply = rig.pool(
        &["stop", WORKER, "--discard", "--park", "-m", "wrong ticket"],
        None,
    );

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(
        *lock(&rig.host.unsaved),
        [ticket_id("T.1")],
        "no branch saved"
    );
    assert!(
        lock(&rig.host.release_reasons)[0]
            .0
            .contains("Its work was discarded.")
    );
    let parked = rig.hub.batches().iter().any(|batch| {
        batch.ops.iter().any(|op| {
            matches!(op, Operation::Update { id, set: Some(set), .. }
                if id == "T.1" && set.allocation == Some(Some(0)))
        })
    });
    assert!(parked, "{:?}", rig.hub.batches());
}

#[test]
fn stopping_a_desktop_ticket_by_id_preserves_the_other_trees_work() {
    let rig = rig(&[]);
    let pool = cli(&rig, 8);
    let desktop = "local_desktop";
    rig.hold(desktop, "T.1");
    rig.hold(desktop, "T.2");

    let ambiguous = rig.pool(&["stop", desktop, "-m", "wrong ticket"], None);
    assert_eq!(ambiguous.exit, Exit::Conflict, "{}", ambiguous.text);
    assert!(ambiguous.text.contains("Pass the ticket ID"));
    assert!(released(&rig).is_empty());

    let reply = rig.pool(&["stop", "T.1", "--discard", "-m", "wrong ticket"], None);
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("its ticket commands ended"));
    assert_eq!(released(&rig), [ticket_id("T.1")]);
    assert_eq!(*lock(&rig.host.unsaved), [ticket_id("T.1")]);
    assert_eq!(
        rig.host.ticket_holders(),
        [(session(desktop), ticket_id("T.2"))]
    );
    assert_eq!(
        *lock(&rig.host.stopped_tickets),
        [(session(desktop), ticket_id("T.1"))]
    );
    assert!(lock(&rig.host.stopped).is_empty());
    assert!(lock(&rig.host.interrupts).is_empty());
    assert!(pool.retired().is_empty());
}

#[test]
fn a_cli_turn_with_two_legacy_claims_is_left_running() {
    let rig = rig(&[]);
    let pool = cli(&rig, 8);
    rig.hold(WORKER, "T.1");
    rig.hold(WORKER, "T.2");

    let reply = rig.pool(&["stop", "T.1", "-m", "wrong ticket"], None);

    assert_eq!(reply.exit, Exit::Conflict, "{}", reply.text);
    assert!(reply.text.contains("holds another ticket"));
    assert!(released(&rig).is_empty());
    assert!(pool.retired().is_empty());
}

#[test]
fn a_worker_on_another_machine_gets_the_order_through_the_hub() {
    let rig = rig(&[]);
    let _pool = cli(&rig, 8);
    let mut elsewhere = detail("T.7", "in_progress", Some("cli-codex-00000003"), &[], "");
    elsewhere.ticket.machine = Some(MachineId::new("m-2").unwrap());
    rig.hub.insert_ticket(elsewhere);

    let reply = rig.pool(&["stop", "T.7", "-m", "wrong model"], None);

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(released(&rig).is_empty(), "nothing is released here");
    let stops = rig.hub.stops();
    let [order] = stops.as_slice() else {
        panic!("one order for the hub, found {stops:?}");
    };
    assert_eq!(order.session, session("cli-codex-00000003"));
    assert!(!order.discard);

    // The machine holding the ticket carries out an order its heartbeat's reply carries.
    rig.hold(WORKER, "T.1");
    let here = StopOrder {
        ticket: ticket_id("T.1"),
        session: session(WORKER),
        reason: "wrong model".to_owned(),
        by: "cli-claude-incident".to_owned(),
        discard: false,
    };
    rig.headless_dispatch
        .heard_stops(&rig.ctx, &reply_with(vec![here]));
    assert_eq!(released(&rig), [ticket_id("T.1")]);
}

#[test]
fn a_session_outside_the_allowed_roles_is_refused() {
    let rig = rig(&[]);
    let _pool = cli(&rig, 8);
    rig.hold(WORKER, "T.1");
    let mut ctx = rig.ctx.clone();
    ctx.session = Some(session("cli-claude-00000009"));
    let refused = crate::pool::PoolVerb::new(rig.headless_dispatch.clone()).run(
        &ctx,
        &super::tests::request(
            "pool",
            &["stop", "T.1", "-m", "mine now"],
            Some("cli-claude-00000009"),
        ),
    );
    assert_eq!(refused.exit, Exit::Conflict, "{}", refused.text);
    assert!(refused.text.contains("refused"), "{}", refused.text);
    assert!(released(&rig).is_empty());

    let no_reason = rig.pool(&["stop", "T.1"], None);
    assert_eq!(no_reason.exit, Exit::Usage, "a reason is required");
}
