//! A planned shutdown tells this machine's sessions to wrap up, stops the ones still holding
//! tickets at the deadline, and says once that the machine is ready to reboot.

use ignite_core::fleet::FleetNotice;
use ignite_core::protocol::hub::{HeartbeatReply, ReleaseCause};
use ignite_core::protocol::tickets::Operation;
use ignite_core::shutdown::Shutdown;
use ignite_core::traits::Clock as _;

use super::tell_tests::claimed;
use super::tests::{Rig, lock, rig, ticket_id};

const WORKER: &str = "cli-claude-00000001";
const PERSON: &str = "local_0a1b2c3d";

fn reply(shutdown: Shutdown) -> HeartbeatReply {
    HeartbeatReply {
        hub_version: "test".to_owned(),
        emergency: None,
        paused_everywhere: false,
        paused_except_master: false,
        fleet: Some(FleetNotice {
            shutdown: Some(shutdown),
            ..FleetNotice::default()
        }),
        reconciled: Vec::new(),
        build_tickets: None,
        shed: None,
        stops: Vec::new(),
        actions: Vec::new(),
    }
}

fn comments(rig: &Rig) -> Vec<String> {
    rig.hub
        .batches()
        .iter()
        .flat_map(|batch| batch.ops.clone())
        .filter_map(|op| match op {
            Operation::Comment { id, .. } => Some(id),
            _ => None,
        })
        .collect()
}

#[test]
fn sessions_are_told_once_then_stopped_at_the_deadline_and_the_machine_is_ready() {
    let rig = rig(&[WORKER]);
    let claimed_at = "2020-01-01T00:00:00.000Z";
    rig.hub
        .insert_ticket(claimed("T.1", WORKER, &[], claimed_at));
    rig.hub
        .insert_ticket(claimed("T.2", PERSON, &[], claimed_at));
    rig.hold(WORKER, "T.1");
    rig.hold(PERSON, "T.2");
    let now = rig.clock.now();
    let shutdown = Shutdown::new(now.plus_seconds(1800.0), now);
    let dispatch = &rig.headless_dispatch;

    // Before the wrap-up time nothing happens.
    assert!(
        dispatch
            .heard_shutdown(&rig.ctx, &reply(shutdown), 0)
            .is_none()
    );
    assert!(comments(&rig).is_empty());

    rig.clock.advance(900.0);
    assert!(
        dispatch
            .heard_shutdown(&rig.ctx, &reply(shutdown), 0)
            .is_none()
    );
    let mut told = comments(&rig);
    told.sort();
    assert_eq!(told, ["T.1", "T.2"], "each holder is told");
    rig.clock.advance(60.0);
    dispatch.heard_shutdown(&rig.ctx, &reply(shutdown), 0);
    assert_eq!(comments(&rig).len(), 2, "and only once");
    assert!(
        lock(&rig.host.releases).is_empty(),
        "nobody is stopped early"
    );

    rig.clock.set(shutdown.at);
    let ready = dispatch.heard_shutdown(&rig.ctx, &reply(shutdown), 0);
    let mut released: Vec<_> = lock(&rig.host.releases)
        .iter()
        .map(|(_, ticket)| ticket.clone())
        .collect();
    released.sort();
    assert_eq!(released, [ticket_id("T.1"), ticket_id("T.2")]);
    assert!(
        lock(&rig.host.release_reasons)
            .iter()
            .all(|(reason, cause)| *cause == ReleaseCause::Stopped && reason.contains("shuts down")),
        "the work is saved and the release does not count against the ticket"
    );
    assert!(lock(&rig.host.unsaved).is_empty());
    let ready = ready.expect("the machine holds nothing, so it may reboot");
    assert!(ready.text.contains("has passed"), "{}", ready.text);
    assert!(
        dispatch
            .heard_shutdown(&rig.ctx, &reply(shutdown), 0)
            .is_none(),
        "the notification is posted once"
    );
}
