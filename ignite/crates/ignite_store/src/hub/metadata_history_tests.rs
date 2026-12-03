//! A metadata change records only the keys that differ, so a large key that stays the same
//! does not grow the ticket's history on every write.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::protocol::tickets::BatchRequest;
use ignite_core::time::Timestamp;

use super::batch::{self, BatchOutcome};
use super::open_in_memory;

fn apply(conn: &mut Connection, ops: &Value) -> Vec<String> {
    let request: BatchRequest = serde_json::from_value(json!({"ops": ops})).unwrap();
    let now = Timestamp::parse("2026-11-17T12:00:00.000Z").unwrap();
    match batch::apply(conn, &request, "worker", "m-test", now).unwrap() {
        BatchOutcome::Applied(reply) => reply.results.iter().map(|r| r.id.to_string()).collect(),
        BatchOutcome::Conflict(conflict) => panic!("conflict: {conflict:?}"),
    }
}

fn last_change(conn: &Connection, id: &str) -> String {
    conn.query_row(
        "SELECT change FROM history WHERE ticket = ?1 ORDER BY seq DESC LIMIT 1",
        [id],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_metadata_change_records_only_the_keys_that_differ() {
    let mut conn = open_in_memory().unwrap();
    let large: Vec<String> = (0..2000).map(|n| format!("unit:check-{n}")).collect();
    let large_size = json!(large).to_string().len();
    let ids = apply(
        &mut conn,
        &json!([{"op": "create", "fields": {
            "title": "Fault", "priority": 2,
            "metadata": {"waiting": large, "tell": 1, "gone": "x"},
        }}]),
    );
    let id = &ids[0];

    apply(
        &mut conn,
        &json!([{"op": "update", "id": id, "set_meta": {"tell": 2, "added": true},
                "unset_meta": ["gone"]}]),
    );
    let change = last_change(&conn, id);
    let parsed: Value = serde_json::from_str(&change).unwrap();
    assert_eq!(
        parsed["metadata"],
        json!([{"added": null, "gone": "x", "tell": 1}, {"added": true, "gone": null, "tell": 2}])
    );
    assert!(
        change.len() < large_size,
        "the row ({} bytes) is smaller than the unchanged key ({large_size} bytes)",
        change.len()
    );
}

fn released_retries(changes: &[Value]) -> i64 {
    let conn = open_in_memory().unwrap();
    for (seq, change) in changes.iter().enumerate() {
        conn.execute(
            "INSERT INTO history (ticket, seq, actor, at, change) VALUES ('A', ?1, 'hub', ?2, ?3)",
            rusqlite::params![
                seq as i64,
                format!("2026-01-01T00:{seq:02}:00.000Z"),
                change.to_string()
            ],
        )
        .unwrap();
    }
    conn.query_row(
        "SELECT count(*) FROM landing_freeze_retries WHERE ticket = 'A'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_landing_retry_is_read_from_rows_of_either_form() {
    let release = json!({"status": ["in_progress", "open"]});
    // The marker was set, then a later change touched only another key.
    let partial = [
        json!({"metadata": [{"landing_retry": null}, {"landing_retry": true}]}),
        json!({"metadata": [{"tell": null}, {"tell": 1}]}),
        release.clone(),
    ];
    assert_eq!(released_retries(&partial), 1);
    // Older rows copied both whole maps; the last one dropped the marker.
    let whole = [
        json!({"metadata": [{}, {"landing_retry": true}]}),
        json!({"metadata": [{"landing_retry": true}, {}]}),
        json!({"metadata": [{}, {"tell": 1}]}),
        release.clone(),
    ];
    assert_eq!(released_retries(&whole), 0);
    let removed = [
        json!({"metadata": [{"landing_retry": null}, {"landing_retry": true}]}),
        json!({"metadata": [{"landing_retry": true}, {"landing_retry": null}]}),
        release,
    ];
    assert_eq!(released_retries(&removed), 0);
}
