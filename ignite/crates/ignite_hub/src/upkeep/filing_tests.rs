//! A report of a sighting that a ticket with its signature already holds files nothing, even
//! after a worker closed that ticket; new evidence reopens a recently closed ticket.

use rusqlite::Connection;

use ignite_core::protocol::tickets::{Operation, Status, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, tickets};

use super::super::signature::Signature;
use super::super::tests::{apply, comment_count, start, ticket};
use super::{Change, Filed, Filing, REOPEN_SECONDS, UPKEEP, file};

fn report(evidence: &str) -> Filing {
    Filing {
        signature: Signature::of_subject("cygnus", "machine-health"),
        evidence: evidence.to_owned(),
        fields: TicketFields {
            title: Some("cygnus is unhealthy".to_owned()),
            body: Some(format!("Seen in {evidence}.")),
            ticket_type: Some(TicketType::Bug),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    }
}

/// A worker, not upkeep, closes the ticket after finding nothing to fix.
fn worker_closes(conn: &mut Connection, id: &str, now: Timestamp) {
    let close = Operation::Close {
        id: id.to_owned(),
        reason: "nothing to fix".to_owned(),
        include_ready: false,
    };
    apply(conn, vec![close], now);
    assert_eq!(ticket(conn, id).status, Status::Closed);
}

fn ticket_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM tickets", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_sighting_a_worker_closed_is_not_filed_again() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let first = file(&mut conn, UPKEEP, &report("boot-1"), clock.now()).unwrap();
    assert_eq!(first.change, Change::Created);
    clock.advance(600.0);
    worker_closes(&mut conn, &first.ticket, clock.now());

    clock.advance(600.0);
    let again = file(&mut conn, UPKEEP, &report("boot-1"), clock.now()).unwrap();
    assert_eq!(
        again,
        Filed {
            ticket: first.ticket.clone(),
            change: Change::Unchanged,
        }
    );
    assert_eq!(ticket_count(&conn), 1);
    assert_eq!(ticket(&conn, &first.ticket).status, Status::Closed);
}

#[test]
fn new_evidence_within_the_window_reopens_a_ticket_a_worker_closed() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let first = file(&mut conn, UPKEEP, &report("boot-1"), clock.now()).unwrap();
    worker_closes(&mut conn, &first.ticket, clock.now());
    let comments = comment_count(&conn, &first.ticket);

    clock.advance(REOPEN_SECONDS - 3_600.0);
    let mut returning = report("boot-2");
    returning.fields.title = Some("cygnus is unhealthy again".to_owned());
    let back = file(&mut conn, UPKEEP, &returning, clock.now()).unwrap();
    assert_eq!(
        back,
        Filed {
            ticket: first.ticket.clone(),
            change: Change::Reopened,
        }
    );
    assert_eq!(ticket_count(&conn), 1);
    let reopened = ticket(&conn, &first.ticket);
    assert_eq!(reopened.status, Status::Open);
    assert_eq!(reopened.title, "cygnus is unhealthy again");
    assert_eq!(reopened.body, "Seen in boot-2.");
    let texts = tickets::comments(&conn, &first.ticket).unwrap();
    assert_eq!(texts.len(), comments + 1);
    assert!(texts.last().unwrap().text.contains("Seen in boot-2."));
}

#[test]
fn new_evidence_after_the_window_files_a_ticket_naming_the_old_one() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let first = file(&mut conn, UPKEEP, &report("boot-1"), clock.now()).unwrap();
    worker_closes(&mut conn, &first.ticket, clock.now());

    clock.advance(REOPEN_SECONDS + 3_600.0);
    let later = file(&mut conn, UPKEEP, &report("boot-2"), clock.now()).unwrap();
    assert_eq!(later.change, Change::Created);
    assert_ne!(later.ticket, first.ticket);
    assert_eq!(ticket(&conn, &first.ticket).status, Status::Closed);
    let body = ticket(&conn, &later.ticket).body;
    assert!(body.contains(&first.ticket), "{body}");
}

#[test]
fn the_signature_lookup_uses_an_index() {
    let conn = hub::open_in_memory().unwrap();
    let plan: Vec<String> = conn
        .prepare(
            "EXPLAIN QUERY PLAN SELECT id FROM tickets
             WHERE json_extract(metadata, '$.ignite_signature') = ?1",
        )
        .unwrap()
        .query_map(["key"], |row| row.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(
        plan.iter().any(|step| step.contains("tickets_signature")),
        "{plan:?}"
    );
}
