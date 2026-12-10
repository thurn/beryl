//! The machine snapshot a heartbeat records: how many ready tickets the machine could run, and
//! what keeps the next one from starting.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::dispatch_pressure::{BUILD_LIMIT_WAIT, DispatchPressure};
use ignite_core::ids::TicketId;
use ignite_core::protocol::machine_state::{MachineSnapshot, PROVIDER_WAIT, StartBlock};
use ignite_store::hub::machine_snapshots;

use super::tests::{at, claim, file, free, open, post, register};

const CLAUDE: &str = r#"[{"name": "claude", "tiers": ["opus", "sonnet"]}]"#;

/// Files three build tickets and claims the first two, so a machine with 6 shared cores holds
/// its limit of 2 build tickets while the third waits.
fn two_build_tickets_held(conn: &mut Connection) -> Vec<TicketId> {
    let ids = file(
        conn,
        &[("one", &[], &[]), ("two", &[], &[]), ("three", &[], &[])],
    );
    for id in &ids {
        conn.execute(
            "UPDATE tickets SET cores = 0.25, body = 'Edit `app/src/main.rs`' WHERE id = ?1",
            [id.as_str()],
        )
        .unwrap();
    }
    for (n, id) in ids[..2].iter().enumerate() {
        let mut body = claim(id.as_str(), &format!("cli-{n}"));
        body["tree"] = json!(format!("tree-0{n}"));
        let (status, reply) = post(conn, "/claims", &body, at(n as f64));
        assert_eq!(status, 200, "{reply}");
    }
    ids
}

/// A heartbeat whose room offers `providers` (JSON), from a machine with 6 shared cores whose
/// two claimed tickets hold build slots.
fn heartbeat(conn: &mut Connection, held: &[TicketId], providers: &str) -> MachineSnapshot {
    let pressure = DispatchPressure {
        build_slots: 6,
        build_slots_free: 4,
        slot_holders: held.iter().cloned().collect(),
        ..DispatchPressure::default()
    };
    let providers: Value = serde_json::from_str(providers).unwrap();
    let body = json!({"machine": "m-1", "version": "d97ed0e", "workers": [], "sample": {
        "pressure": pressure, "reclaimable": null, "cpu_percent": null, "queued_cores": 0,
        "swap_used_mb": null, "idle_workers": 3,
        "room": {"start": 3, "providers": providers},
        "free_ticket_trees": 4, "admit_cores": 6, "draining": false, "shared_failure": null,
    }});
    let (status, reply) = post(conn, "/machines/heartbeat", &body, at(10.0));
    assert_eq!(status, 200, "{reply}");
    machine_snapshots::latest(conn, "m-1").unwrap().unwrap()
}

#[test]
fn a_machine_at_its_build_ticket_limit_reports_the_waiting_ticket_and_the_limit() {
    let mut conn = open();
    register(&mut conn);
    let ids = two_build_tickets_held(&mut conn);

    let snapshot = heartbeat(&mut conn, &ids[..2], CLAUDE);

    assert_eq!(snapshot.ready_tickets, 1, "{snapshot:?}");
    assert_eq!(snapshot.next_ticket.as_ref(), Some(&ids[2]), "{snapshot:?}");
    assert_eq!(
        snapshot.start_block,
        Some(StartBlock::Pacing),
        "{snapshot:?}"
    );
    let reason = snapshot.start_reason.unwrap();
    assert!(reason.contains(BUILD_LIMIT_WAIT), "{reason}");
    assert!(reason.contains("2 build tickets held, limit 2"), "{reason}");
}

#[test]
fn a_restarted_daemon_offering_no_provider_yet_still_reports_the_waiting_ticket() {
    let mut conn = open();
    register(&mut conn);
    // Before the restart the daemon asked for work offering claude.
    let mut ask = free("m-1", &[]);
    ask.as_object_mut().unwrap().remove("idle_workers");
    ask["room"] = json!({"start": 3, "providers": serde_json::from_str::<Value>(CLAUDE).unwrap()});
    let (status, reply) = post(&mut conn, "/next", &ask, at(0.0));
    assert_eq!(status, 200, "{reply}");
    let ids = two_build_tickets_held(&mut conn);

    // No probe has passed since the restart, so the room offers no provider.
    let snapshot = heartbeat(&mut conn, &ids[..2], "[]");

    assert_eq!(snapshot.ready_tickets, 1, "{snapshot:?}");
    assert_eq!(snapshot.next_ticket.as_ref(), Some(&ids[2]), "{snapshot:?}");
    assert_eq!(
        snapshot.start_block,
        Some(StartBlock::Workers),
        "{snapshot:?}"
    );
    let reason = snapshot.start_reason.clone().unwrap();
    assert!(reason.contains(PROVIDER_WAIT), "{reason}");
    assert!(reason.contains("2 build tickets held, limit 2"), "{reason}");
    assert!(!snapshot.readings()[4].1.contains("No eligible ticket"));
}

#[test]
fn a_machine_that_never_offered_a_provider_names_the_missing_provider() {
    let mut conn = open();
    register(&mut conn);
    let ids = two_build_tickets_held(&mut conn);

    let snapshot = heartbeat(&mut conn, &ids[..2], "[]");

    assert_eq!(snapshot.ready_tickets, 0, "{snapshot:?}");
    assert_eq!(snapshot.next_ticket, None, "{snapshot:?}");
    assert_eq!(
        snapshot.start_block,
        Some(StartBlock::Workers),
        "{snapshot:?}"
    );
    assert!(snapshot.start_reason.unwrap().contains(PROVIDER_WAIT));
}
