//! A kind of automatic ticket that workers close three times in a row with no result gets one
//! loop ticket, and no new ticket of that kind while the loop ticket is open.

use rusqlite::Connection;

use ignite_core::fakes::FakeClock;
use ignite_core::protocol::tickets::{BatchRequest, Operation, Status, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::{self, tickets};

use super::super::filing::{Change, Filed, Filing, UPKEEP, file as file_report};
use super::super::signature::Signature;
use super::super::tests::{apply, comment_count, create, start, ticket};
use super::{CATEGORY, SUPPRESSED_KEY, file};

/// The justiciar's report of a loop on cygnus, the alert of 2026-12-03.
fn report(evidence: &str, priority: u8) -> Filing {
    Filing {
        signature: Signature::of_subject("loop:ignite-sender@m-cf83bfb6", "justiciar"),
        evidence: evidence.to_owned(),
        fields: TicketFields {
            title: Some("ignite-sender loops on cygnus".to_owned()),
            body: Some(format!("Seen in {evidence}.")),
            ticket_type: Some(TicketType::Bug),
            priority: Some(priority),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    }
}

/// Applies `ops` as the worker session `session`.
fn as_session(conn: &mut Connection, session: &str, ops: Vec<Operation>, now: Timestamp) {
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops,
    };
    match batch::apply(conn, &request, session, "m-1", now).unwrap() {
        BatchOutcome::Applied(_) => {}
        BatchOutcome::Conflict(conflict) => panic!("conflict at {}", conflict.failed),
    }
}

/// A report files or reopens a ticket, and a worker claims it and closes it after finding
/// nothing to do; with `repair`, the worker first changes the ticket `repair` names.
fn round(
    conn: &mut Connection,
    clock: &FakeClock,
    evidence: &str,
    session: &str,
    repair: Option<&str>,
) -> String {
    let filed = file_report(conn, UPKEEP, &report(evidence, 1), clock.now()).unwrap();
    assert!(
        matches!(filed.change, Change::Created | Change::Reopened),
        "{filed:?}"
    );
    let id = filed.ticket;
    clock.advance(60.0);
    as_session(
        conn,
        session,
        vec![Operation::Claim { id: id.clone() }],
        clock.now(),
    );
    clock.advance(600.0);
    if let Some(other) = repair {
        let edit = Operation::Update {
            id: other.to_owned(),
            set: Some(TicketFields {
                priority: Some(3),
                ..TicketFields::default()
            }),
            add_labels: Vec::new(),
            remove_labels: Vec::new(),
            set_meta: std::collections::BTreeMap::new(),
            unset_meta: Vec::new(),
        };
        as_session(conn, session, vec![edit], clock.now());
    }
    let close = Operation::Close {
        id: id.clone(),
        reason: "nothing to do: the sender is healthy".to_owned(),
        include_ready: false,
    };
    as_session(conn, session, vec![close], clock.now());
    clock.advance(600.0);
    id
}

fn loop_tickets(conn: &Connection) -> Vec<String> {
    conn.prepare(
        "SELECT id FROM tickets WHERE metadata ->> '$.ignite_fault.category' = ?1 ORDER BY id",
    )
    .unwrap()
    .query_map([CATEGORY], |row| row.get(0))
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

fn ticket_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM tickets", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn three_closes_with_no_result_file_one_loop_ticket_and_hold_back_a_fourth() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut closed = Vec::new();
    for (n, session) in ["cli-a", "cli-b", "cli-c"].into_iter().enumerate() {
        assert!(file(&mut conn, clock.now()).unwrap().is_empty());
        closed.push(round(
            &mut conn,
            &clock,
            &format!("boot-{n}"),
            session,
            None,
        ));
    }
    let filed = file(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1, "{filed:?}");
    assert_eq!(filed[0].change, Change::Created);
    let loop_id = filed[0].ticket.clone();
    let held = ticket(&conn, &loop_id);
    assert_eq!(held.priority, 1);
    assert_eq!(held.status, Status::Open);
    for label in [CATEGORY, "hub", "tier:high"] {
        assert!(held.labels.iter().any(|l| l == label), "{:?}", held.labels);
    }
    for id in &closed {
        assert!(held.body.contains(id.as_str()), "{}", held.body);
    }
    assert!(held.body.contains("nothing to do: the sender is healthy"));
    assert!(held.title.contains("justiciar:loop"), "{}", held.title);

    // The next pass files no second loop ticket.
    assert!(file(&mut conn, clock.now()).unwrap().is_empty());
    let count = ticket_count(&conn);
    let comments = comment_count(&conn, &loop_id);

    // A fourth report is recorded on the loop ticket, not filed.
    let fourth = file_report(&mut conn, UPKEEP, &report("boot-3", 1), clock.now()).unwrap();
    assert_eq!(
        fourth,
        Filed {
            ticket: loop_id.clone(),
            change: Change::Updated,
        }
    );
    assert_eq!(ticket_count(&conn), count);
    assert_eq!(comment_count(&conn, &loop_id), comments);
    let record = &ticket(&conn, &loop_id).metadata[SUPPRESSED_KEY];
    assert_eq!(record["count"], 1);
    assert_eq!(record["sightings"][0]["evidence"], "boot-3");
    assert_eq!(loop_tickets(&conn), vec![loop_id]);
}

#[test]
fn a_close_that_repairs_another_ticket_resets_the_count() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let other = apply(
        &mut conn,
        vec![create("an epic", TicketType::Epic, None, &[])],
        clock.now(),
    )
    .remove(0);
    round(&mut conn, &clock, "boot-0", "cli-a", None);
    round(&mut conn, &clock, "boot-1", "cli-b", Some(&other));
    round(&mut conn, &clock, "boot-2", "cli-c", None);
    round(&mut conn, &clock, "boot-3", "cli-d", None);
    assert!(file(&mut conn, clock.now()).unwrap().is_empty());
    assert!(loop_tickets(&conn).is_empty());

    round(&mut conn, &clock, "boot-4", "cli-e", None);
    assert_eq!(file(&mut conn, clock.now()).unwrap().len(), 1);
}

#[test]
fn a_held_back_p0_report_raises_the_loop_ticket_to_p0_with_a_comment() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    for (n, session) in ["cli-a", "cli-b", "cli-c"].into_iter().enumerate() {
        round(&mut conn, &clock, &format!("boot-{n}"), session, None);
    }
    let loop_id = file(&mut conn, clock.now()).unwrap().remove(0).ticket;
    let comments = comment_count(&conn, &loop_id);
    let count = ticket_count(&conn);

    let urgent = file_report(&mut conn, UPKEEP, &report("boot-9", 0), clock.now()).unwrap();
    assert_eq!(urgent.ticket, loop_id);
    assert_eq!(ticket_count(&conn), count);
    let held = ticket(&conn, &loop_id);
    assert_eq!(held.priority, 0);
    let texts = tickets::comments(&conn, &loop_id).unwrap();
    assert_eq!(texts.len(), comments + 1);
    let text = &texts.last().unwrap().text;
    assert!(text.contains("P0") && text.contains("boot-9"), "{text}");
}
