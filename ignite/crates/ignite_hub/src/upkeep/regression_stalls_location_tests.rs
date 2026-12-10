//! Fixes after which a check fails at a different place are not failed fixes.

use ignite_core::fakes::FakeClock;
use ignite_core::ids::{CheckName, Commit, InputHash, MachineId};
use ignite_core::protocol::hub::{RegressionReport, ResultKey, TipFailure, TipState, TipVerified};
use ignite_core::protocol::tickets::{Operation, TicketType};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, tips};
use rusqlite::{Connection, params};

use super::filing::Author;
use super::regression_stalls::{Stall, open};
use super::regressions;
use super::tests::{apply, create, start};

const CHECK: &str = "pyre:tools";

fn output(place: &str) -> String {
    format!("{CHECK} failed at {place}:\nerror")
}

fn report(place: &str, commit: &str) -> RegressionReport {
    serde_json::from_value(serde_json::json!({
        "check": CHECK, "first_bad": commit, "last_good": "aaaa", "output": output(place),
    }))
    .unwrap()
}

/// Lands a fix `commit` on `ticket`, fails a tip containing it, and files the failure at `place`.
fn fix_and_fail(conn: &mut Connection, clock: &FakeClock, id: &str, commit: &str, place: &str) {
    clock.advance(60.0);
    apply(
        conn,
        vec![Operation::Close {
            id: id.to_owned(),
            reason: "fixed".to_owned(),
            include_ready: false,
        }],
        clock.now(),
    );
    conn.execute(
        "INSERT INTO history (ticket, seq, actor, at, change)
         VALUES (?1, 1000000 + (SELECT count(*) FROM history WHERE ticket = ?1), 'w', ?2, ?3)",
        params![
            id,
            clock.now().to_string(),
            serde_json::json!({"landed": [null, {"commits": [commit]}]}).to_string()
        ],
    )
    .unwrap();
    // `Ticket::landed` is read from the ticket row, the history carries the same fact.
    conn.execute(
        "UPDATE tickets SET landed = ?2, landed_at = ?3 WHERE id = ?1",
        params![
            id,
            serde_json::json!({"commits": [commit], "files": [], "note": ""}).to_string(),
            clock.now().to_string()
        ],
    )
    .unwrap();
    clock.advance(60.0);
    let commit_id = Commit::new(commit).unwrap();
    tips::verified(
        conn,
        &TipVerified {
            commit: commit_id.clone(),
            machine: MachineId::new("m-1").unwrap(),
            state: TipState::Failed,
            regression_passes: None,
            regression_absences: None,
            failed_descendant: None,
            failure: Some(TipFailure {
                checks: vec![ResultKey {
                    check: CheckName::new(CHECK).unwrap(),
                    hash: InputHash::new("a".repeat(64)).unwrap(),
                    platform: None,
                }],
                unverified_commits: vec![commit_id],
            }),
        },
        clock.now(),
    )
    .unwrap();
    clock.advance(1.0);
    let author = Author {
        actor: "hub",
        machine: "m-1",
    };
    regressions::file(conn, author, &report(place, commit), clock.now()).unwrap();
}

fn stall_after(places: [&str; 3]) -> Option<Stall> {
    let mut conn = hub::open_in_memory().unwrap();
    let clock = start();
    let id = apply(
        &mut conn,
        vec![create("Regression: pyre:tools", TicketType::Bug, None, &[])],
        clock.now(),
    )
    .remove(0);
    tips::regression(&conn, &report(places[0], "bbbb"), &id).unwrap();
    fix_and_fail(&mut conn, &clock, &id, "cccc", places[1]);
    fix_and_fail(&mut conn, &clock, &id, "dddd", places[2]);
    open(&conn, clock.now()).unwrap().remove(&id).flatten()
}

#[test]
fn fixes_followed_by_failures_at_different_places_raise_no_failed_fixes_stall() {
    assert!(!matches!(
        stall_after(["a.py:1", "b.py:2", "c.py:3"]),
        Some(Stall::FailedFixes(_))
    ));
}

#[test]
fn two_fixes_followed_by_the_same_failure_place_raise_a_failed_fixes_stall() {
    assert_eq!(
        stall_after(["a.py:1", "a.py:1", "a.py:1"]),
        Some(Stall::FailedFixes(2))
    );
}
