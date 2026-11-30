//! A recovery starts at a reported revert and can cross multiple claims and releases.

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::open_in_memory;

fn write_history(conn: &Connection, changes: &[Value]) {
    for (seq, change) in changes.iter().enumerate() {
        conn.execute(
            "INSERT INTO history (ticket, seq, actor, at, change) VALUES ('A', ?1, 'hub', ?2, ?3)",
            params![seq as i64, at(seq), change.to_string()],
        )
        .unwrap();
    }
}

fn at(seq: usize) -> String {
    format!("2026-01-01T00:{seq:02}:00.000Z")
}

fn land(previous: Option<&str>, seq: usize) -> Value {
    json!({"landed_at": [previous, at(seq)]})
}

fn report(previous: Option<&str>, next: &str) -> Value {
    json!({"metadata": [previous.map(|revert| json!({"reverted": {"revert": revert}})),
                       {"reverted": {"revert": next}}]})
}

fn claim(seq: usize) -> Value {
    json!({"status": ["open", "in_progress"], "claimed_at": [null, at(seq)]})
}

type Recovery = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn recoveries(conn: &Connection) -> Vec<Recovery> {
    conn.prepare(
        "SELECT revert, reverted_at, previous_landed_at, claimed_at, finished_at, outcome
         FROM landing_recoveries WHERE ticket = 'A' ORDER BY reverted_at",
    )
    .unwrap()
    .query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

#[test]
fn each_revert_uses_its_own_landing_and_first_claim() {
    let conn = open_in_memory().unwrap();
    write_history(
        &conn,
        &[
            claim(0),
            land(None, 1),
            report(None, "one"),
            claim(3),
            report(Some("one"), "one"), // An unrelated metadata update retained the marker.
            json!({"status": ["in_progress", "open"], "claimed_at": [at(3), null]}),
            claim(6),
            land(Some(&at(1)), 7),
            json!({"status": ["in_progress", "closed"]}),
            report(None, "two"),
        ],
    );
    assert_eq!(
        recoveries(&conn),
        [
            (
                "one".into(),
                at(2),
                Some(at(1)),
                Some(at(3)),
                Some(at(7)),
                Some("landed".into())
            ),
            ("two".into(), at(9), Some(at(7)), None, None, None),
        ]
    );
}

#[test]
fn superseded_or_closed_recoveries_do_not_pick_up_a_later_claim_or_landing() {
    let conn = open_in_memory().unwrap();
    write_history(
        &conn,
        &[
            report(None, "one"),
            report(Some("one"), "two"),
            json!({"status": ["open", "closed"]}),
            json!({"status": ["closed", "open"]}),
            claim(4),
            land(None, 5),
        ],
    );
    assert_eq!(
        recoveries(&conn),
        [
            (
                "one".into(),
                at(0),
                None,
                None,
                Some(at(1)),
                Some("superseded".into())
            ),
            (
                "two".into(),
                at(1),
                None,
                None,
                Some(at(2)),
                Some("closed".into())
            ),
        ]
    );
}
