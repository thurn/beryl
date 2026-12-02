//! A pool worker's landing on a much slower machine moves to a faster machine with room, and
//! the release that follows is not counted and leaves a landing retry for the faster machine. A
//! landing that stays says why, for itself or for each machine passed over.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::fleet::MachineState;
use ignite_core::time::Timestamp;
use ignite_store::hub;

use super::super::placement_tests::{capacity, record};
use super::super::speed_tests::fleet;
use super::super::tests::{at, claim, file, free, post, release};

const WORKER: &str = "cli-claude-7";

/// Files a ticket with `labels` and claims it for [`WORKER`] on `machine`.
fn claimed(conn: &mut Connection, machine: &str, labels: &[&str]) -> String {
    let id = file(conn, &[("change the engine", labels, &[])])
        .remove(0)
        .to_string();
    let mut body = claim(&id, WORKER);
    body["machine"] = json!(machine);
    let (status, reply) = post(conn, "/claims", &body, at(2.0));
    assert_eq!(status, 200, "{reply}");
    id
}

/// The hub's reply to whether the landing of `ticket` on `machine` moves.
fn ask(conn: &mut Connection, machine: &str, ticket: &str, now: Timestamp) -> Value {
    let ask = json!({"machine": machine, "session": WORKER, "ticket": ticket,
                     "files": ["src/a.rs"]});
    let (status, reply) = post(conn, "/landing/move", &ask, now);
    assert_eq!(status, 200, "{reply}");
    reply
}

/// The machine the hub moves the landing of `ticket` on `machine` to, or `None`.
fn moved_to(conn: &mut Connection, machine: &str, ticket: &str, now: Timestamp) -> Option<String> {
    ask(conn, machine, ticket, now)["to"]["machine"]
        .as_str()
        .map(str::to_owned)
}

/// Why `reply` passed over `machine`, or `None` when it did not.
fn passed_over(reply: &Value, machine: &str) -> Option<String> {
    reply["passed_over"]
        .as_array()?
        .iter()
        .find(|passed| passed["machine"] == machine)
        .map(|passed| passed["reason"].as_str().unwrap().to_owned())
}

/// Asks from cygnus (`m-3`, speed 0.13) and returns why jarvis was passed over.
fn jarvis_reason(conn: &mut Connection, id: &str, now: Timestamp) -> String {
    let reply = ask(conn, "m-3", id, now);
    passed_over(&reply, "jarvis").unwrap_or_else(|| panic!("jarvis was not passed over: {reply}"))
}

fn set_state(conn: &mut Connection, name: &str, state: MachineState) {
    let mut settings = hub::fleet_settings::settings(conn).unwrap();
    let version = settings.version;
    settings.machines.entry(name.to_owned()).or_default().state = state;
    hub::fleet_settings::put(conn, version, settings, "operator", at(1.5)).unwrap();
}

fn metadata(conn: &Connection, ticket: &str) -> Value {
    let text: String = conn
        .query_row(
            "SELECT metadata FROM tickets WHERE id = ?1",
            [ticket],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn counted_releases(conn: &Connection, ticket: &str) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM ticket_releases WHERE ticket = ?1",
        [ticket],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_landing_on_a_much_slower_machine_moves_and_its_release_leaves_a_landing_retry() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    assert_eq!(
        moved_to(&mut conn, "m-3", &id, at(3.0)).as_deref(),
        Some("jarvis")
    );
    assert_eq!(metadata(&conn, &id)["landing_moved_from"], "m-3");

    let mut body = release(&id, WORKER);
    body["machine"] = json!("m-3");
    body["branch"] = json!(format!("refs/ignite/tickets/{id}"));
    let (status, reply) = post(&mut conn, "/release", &body, at(4.0));
    assert_eq!(status, 200, "{reply}");
    let meta = metadata(&conn, &id);
    assert_eq!(meta["landing_retry"], true);
    assert!(meta.get("landing_moved_from").is_none(), "{meta}");
    assert_eq!(counted_releases(&conn, &id), 0);

    record(&conn, "m-1", &capacity(true), at(5.0));
    let (status, reply) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(5.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["ticket"], id.as_str());
}

#[test]
fn a_landing_stays_when_no_faster_machine_is_twice_as_fast() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-2", &[]);
    let reply = ask(&mut conn, "m-2", &id, at(3.0));
    assert!(reply.get("to").is_none(), "{reply}");
    assert_eq!(
        passed_over(&reply, "jarvis").as_deref(),
        Some("runs checks at speed 1.00, not twice this machine's 0.79")
    );
    assert!(metadata(&conn, &id).get("landing_moved_from").is_none());
}

#[test]
fn a_machine_that_is_not_active_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    set_state(&mut conn, "jarvis", MachineState::ChecksOnly);
    let id = claimed(&mut conn, "m-3", &[]);
    assert_eq!(jarvis_reason(&mut conn, &id, at(3.0)), "is checks-only");
}

#[test]
fn a_machine_without_a_recent_capacity_report_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    record(&conn, "m-2", &capacity(true), at(100.0));
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(101.0)),
        "has not reported its capacity in the last minute"
    );
}

#[test]
fn a_machine_under_memory_pressure_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    let mut pressed = capacity(true);
    pressed.memory_pressed = true;
    record(&conn, "m-1", &pressed, at(2.5));
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(3.0)),
        "is under memory pressure"
    );
}

#[test]
fn a_machine_whose_room_is_reserved_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    for ticket in ["t-a", "t-b"] {
        conn.execute(
            "INSERT INTO reservations (ticket, machine, session, expires_at)
             VALUES (?1, 'm-1', 'cli-claude-9', ?2)",
            (ticket, at(60.0).to_string()),
        )
        .unwrap();
    }
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(3.0)),
        "its room for 2 workers is taken by 2 reservations"
    );
}

#[test]
fn a_machine_without_a_free_build_slot_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    let mut full = capacity(true);
    full.build_space.as_mut().unwrap().free = 0;
    record(&conn, "m-1", &full, at(2.5));
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(3.0)),
        "has no free build slot"
    );
}

#[test]
fn a_machine_without_a_provider_for_the_tier_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &["tier:high"]);
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(3.0)),
        "offers no provider for the ticket (claude does not run tier high)"
    );
}

#[test]
fn a_machine_on_another_os_than_the_ticket_needs_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    conn.execute(
        "UPDATE tickets SET needs_os = 'windows' WHERE id = ?1",
        [id.as_str()],
    )
    .unwrap();
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(3.0)),
        "runs macos, and the ticket needs windows"
    );
}

#[test]
fn a_machine_that_cannot_run_a_required_check_family_is_passed_over() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    let families = json!({"desktop": {"platforms": ["windows"], "paths": ["src/**"]}});
    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('dispatch_check_families', ?1)",
        [families.to_string()],
    )
    .unwrap();
    assert_eq!(
        jarvis_reason(&mut conn, &id, at(3.0)),
        "does not run check family desktop on macos"
    );
}

#[test]
fn a_landing_stays_when_the_faster_machines_have_no_room() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    let mut full = capacity(true);
    full.worker_room = 0;
    record(&conn, "m-1", &full, at(2.5));
    record(&conn, "m-2", &full, at(2.5));
    let reply = ask(&mut conn, "m-3", &id, at(3.0));
    assert!(reply.get("to").is_none(), "{reply}");
    assert_eq!(
        passed_over(&reply, "multivac").as_deref(),
        Some("has no room to start a worker")
    );
}

/// A machine pin says where the work runs. Once the worker lands, the work is finished, so a
/// pinned landing moves like any other, and the next machine takes the landing retry even though
/// the pin names the slow machine.
#[test]
fn a_landing_pinned_to_a_slow_machine_moves_and_lands_elsewhere() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &["machine:cygnus"]);
    assert_eq!(
        moved_to(&mut conn, "m-3", &id, at(3.0)).as_deref(),
        Some("jarvis")
    );
    let mut body = release(&id, WORKER);
    body["machine"] = json!("m-3");
    body["branch"] = json!(format!("refs/ignite/tickets/{id}"));
    assert_eq!(post(&mut conn, "/release", &body, at(4.0)).0, 200);
    record(&conn, "m-1", &capacity(true), at(5.0));
    let (status, reply) = post(&mut conn, "/next", &free("m-1", &["local_a"]), at(5.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["ticket"], id.as_str());
}

#[test]
fn a_landing_pinned_to_a_provider_stays() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &["provider:claude"]);
    let reply = ask(&mut conn, "m-3", &id, at(3.0));
    assert!(reply.get("to").is_none(), "{reply}");
    assert_eq!(reply["stays"], "the ticket is pinned to provider claude");
}

#[test]
fn an_ordinary_release_after_a_move_from_another_machine_still_counts() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    conn.execute(
        "UPDATE tickets SET metadata = json_set(metadata, '$.landing_moved_from', 'm-9')
         WHERE id = ?1",
        [id.as_str()],
    )
    .unwrap();
    let mut body = release(&id, WORKER);
    body["machine"] = json!("m-3");
    let (status, reply) = post(&mut conn, "/release", &body, at(4.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(counted_releases(&conn, &id), 1);
    assert!(metadata(&conn, &id).get("landing_retry").is_none());
}
