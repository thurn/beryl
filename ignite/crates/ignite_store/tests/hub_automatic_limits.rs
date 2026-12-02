//! The limits on tickets Ignite files on its own (`batch::automatic`): at most three tickets
//! holding open regressions, and at most twenty other automatic root tickets an hour.

use rusqlite::{Connection, params};

use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::hub::batch::automatic::{OPEN_REGRESSION_TICKETS, ROOTS_PER_HOUR};
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::{StoreError, hub};

fn now() -> Timestamp {
    Timestamp::parse("2026-12-02T03:31:00Z").unwrap()
}

fn request(title: &str, labels: &[&str]) -> BatchRequest {
    BatchRequest {
        preconditions: Vec::new(),
        ops: vec![Operation::Create {
            fields: TicketFields {
                title: Some(title.to_owned()),
                ticket_type: Some(TicketType::Bug),
                labels: Some(labels.iter().map(|&label| label.to_owned()).collect()),
                ..TicketFields::default()
            },
            parent: None,
            deps: Vec::new(),
            request_key: None,
        }],
    }
}

fn applied(outcome: Result<BatchOutcome, StoreError>) -> Result<String, StoreError> {
    match outcome? {
        BatchOutcome::Applied(reply) => Ok(reply.results[0].id.to_string()),
        BatchOutcome::Conflict(conflict) => panic!("conflict: {conflict:?}"),
    }
}

fn automatic(conn: &mut Connection, title: &str, labels: &[&str]) -> Result<String, StoreError> {
    applied(batch::apply_automatic(
        conn,
        &request(title, labels),
        "ignite-upkeep",
        "",
        now(),
    ))
}

/// The step reverted after the 2026-12-02 incident: a ticket and a regression row for each
/// switched-off check, created directly instead of through the hub's regression filer.
#[test]
fn a_step_that_skips_the_regression_filer_gets_three_tickets_not_one_per_check() {
    let mut conn = hub::open_in_memory().unwrap();
    let mut filed = Vec::new();
    for n in 0..50 {
        let check = format!("client-test:check_{n}");
        match automatic(&mut conn, &format!("Regression: {check}"), &["regression"]) {
            Ok(ticket) => {
                conn.execute(
                    "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state,
                       platform) VALUES (?1, ?2, 'aaaa', 'aaaa', 'open', '')",
                    params![check, ticket],
                )
                .unwrap();
                filed.push(ticket);
            }
            Err(StoreError::Rejected(why)) => assert!(why.contains("limit is 3"), "{why}"),
            Err(error) => panic!("{error}"),
        }
    }
    assert_eq!(filed.len(), OPEN_REGRESSION_TICKETS);
}

#[test]
fn people_and_incidents_are_not_limited_and_regressions_skip_the_hourly_count() {
    let mut conn = hub::open_in_memory().unwrap();
    for n in 0..ROOTS_PER_HOUR {
        automatic(&mut conn, &format!("Finding {n}"), &[]).unwrap();
    }
    let refused = automatic(&mut conn, "One too many", &[]);
    assert!(
        matches!(&refused, Err(StoreError::Rejected(why)) if why.contains("limit is 20")),
        "{refused:?}"
    );
    let incident = automatic(&mut conn, "The limit was reached", &["incident"]).unwrap();
    assert!(incident.starts_with('I'), "{incident}");
    automatic(&mut conn, "Regression: a failing check", &["regression"]).unwrap();
    let person = applied(batch::apply(
        &mut conn,
        &request("A person's ticket", &[]),
        "local_person",
        "m-1",
        now(),
    ))
    .unwrap();
    assert!(person.starts_with('T'), "{person}");
}
