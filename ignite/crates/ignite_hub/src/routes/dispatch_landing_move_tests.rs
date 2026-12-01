//! A pool worker's landing on a much slower machine moves to a faster machine with room, and
//! the release that follows is not counted and leaves a landing retry for the faster machine.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::time::Timestamp;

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

/// The machine the hub moves the landing of `ticket` on `machine` to, or `None`.
fn moved_to(conn: &mut Connection, machine: &str, ticket: &str, now: Timestamp) -> Option<String> {
    let ask = json!({"machine": machine, "session": WORKER, "ticket": ticket,
                     "files": ["src/a.rs"]});
    let (status, reply) = post(conn, "/landing/move", &ask, now);
    assert_eq!(status, 200, "{reply}");
    reply["to"]["machine"].as_str().map(str::to_owned)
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
    assert_eq!(moved_to(&mut conn, "m-2", &id, at(3.0)), None);
    assert!(metadata(&conn, &id).get("landing_moved_from").is_none());
}

#[test]
fn a_landing_stays_when_the_faster_machines_have_no_room() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &[]);
    let mut full = capacity(true);
    full.worker_room = 0;
    record(&conn, "m-1", &full, at(2.5));
    record(&conn, "m-2", &full, at(2.5));
    assert_eq!(moved_to(&mut conn, "m-3", &id, at(3.0)), None);
}

#[test]
fn a_landing_pinned_to_its_machine_stays() {
    let mut conn = fleet(["1.0", "0.79", "0.13"], at(1.0));
    let id = claimed(&mut conn, "m-3", &["machine:cygnus"]);
    assert_eq!(moved_to(&mut conn, "m-3", &id, at(3.0)), None);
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
