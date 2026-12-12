//! A regression held by a worker on a machine set off is stopped by the hub; one held on a
//! silent machine still goes to a justiciar.

use ignite_core::config::Os;
use ignite_core::fakes::FakeClock;
use ignite_core::fleet::MachineState;
use ignite_core::ids::MachineId;
use ignite_core::protocol::hub::MachineRegister;
use ignite_core::protocol::tickets::TicketType;
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, fleet, fleet_settings, shed};
use rusqlite::{Connection, params};

use super::justiciar::{self, MASTER_LAG_SECONDS};
use super::tests::{apply, create, start};

fn register(conn: &Connection, now: Timestamp) {
    fleet::register(
        conn,
        &MachineRegister {
            machine: MachineId::new("m-cygnus").unwrap(),
            name: "cygnus".to_owned(),
            os: Os::Macos,
            cores: 12,
            memory_mb: 32_768,
            families: Vec::new(),
            version: "v".to_owned(),
        },
        now,
    )
    .unwrap();
}

/// A landing that `master` lacks, and a regression held by a worker on `m-cygnus`.
fn held_regression(conn: &mut Connection, clock: &FakeClock) -> String {
    let landed = apply(
        conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET status = 'closed', closed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), landed[0]],
    )
    .unwrap();
    conn.execute(
        "UPDATE tickets SET landed = ?2, landed_at = ?1 WHERE id = ?3",
        params![
            clock.now().to_string(),
            serde_json::json!({"commits": ["c0ffee1"], "files": [], "note": ""}).to_string(),
            landed[0]
        ],
    )
    .unwrap();
    let ids = apply(
        conn,
        vec![create("fails", TicketType::Bug, None, &[])],
        clock.now(),
    );
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('quality:unit', ?1, 'bbbbbbb', 'aaaaaaa', 'open')",
        [&ids[0]],
    )
    .unwrap();
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = 'w', session = 'w',
         machine = 'm-cygnus', claimed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), ids[0]],
    )
    .unwrap();
    ids[0].clone()
}

#[test]
fn a_holder_on_an_off_machine_gets_a_stop_order_and_no_justiciar_ticket() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    register(&conn, clock.now());
    let regression = held_regression(&mut conn, &clock);
    clock.advance(MASTER_LAG_SECONDS + 1.0);
    conn.execute(
        "UPDATE machines SET last_seen = ?1 WHERE id = 'm-cygnus'",
        [clock.now().to_string()],
    )
    .unwrap();
    fleet_settings::set_machine_state(
        &mut conn,
        "m-cygnus",
        MachineState::Off,
        "ic",
        clock.now(),
    )
    .unwrap();

    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );
    let stops = shed::take_stops(&conn, "m-cygnus").unwrap();
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].ticket.as_str(), regression);
    assert!(stops[0].reason.contains("cygnus"), "{}", stops[0].reason);
}

#[test]
fn a_holder_on_a_silent_machine_still_goes_to_a_justiciar() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    register(&conn, clock.now());
    let regression = held_regression(&mut conn, &clock);
    // The machine's last heartbeat is the registration, long before now.
    clock.advance(MASTER_LAG_SECONDS + 1.0);
    fleet_settings::set_machine_state(
        &mut conn,
        "m-cygnus",
        MachineState::Off,
        "ic",
        clock.now(),
    )
    .unwrap();

    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert!(
        super::tests::ticket(&conn, &filed[0].ticket)
            .body
            .contains(&regression)
    );
    assert!(shed::take_stops(&conn, "m-cygnus").unwrap().is_empty());
}
