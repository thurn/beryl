//! A pass that finds no new flaky record and no new fix outcome skips the scans of both remedy
//! steps, which a `meta` mark per step shows. A new record is handled on the next pass.

use rusqlite::{Connection, params};

use ignite_core::config::Rules;
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, checks, fix_outcomes, meta};

use super::tests::{list_check, start};
use super::{flaky, invalid_checks};
use crate::upkeep::guard_tests::flaky as report;

fn add_close(conn: &Connection, seq: i64, check: &str, now: Timestamp) {
    conn.execute(
        "INSERT INTO check_fix_outcomes
            (close_seq, check_name, ticket, at, outcome, source, first_bad, fixing_commit, remedy_ticket)
         VALUES (?1, ?2, 'REG01', ?3, 'test-only', 'regression', 'aaaa', 'bbbb', '')",
        params![seq, check, now.to_string()],
    )
    .unwrap();
}

fn unfiled(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM flaky WHERE filed IS NULL", [], |r| {
        r.get(0)
    })
    .unwrap()
}

#[test]
fn a_pass_with_nothing_new_skips_the_flaky_scan_and_a_new_flake_is_handled() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let rules = Rules::default();
    list_check(&mut conn, "rust:a");
    list_check(&mut conn, "rust:b");

    checks::record_flaky(&conn, &report("rust:a", "aaaa", "m-1:run-1"), clock.now()).unwrap();
    let first = flaky::handle(&mut conn, &rules, clock.now()).unwrap();
    assert_eq!(first.filed.len(), 1);
    // The first pass changed what the mark counts, so the next one reads once more and then
    // keeps the settled mark.
    let settle = flaky::handle(&mut conn, &rules, clock.now()).unwrap();
    assert!(settle.filed.is_empty());
    let settled = meta::mark(&conn, flaky::MARK).unwrap();
    assert_eq!(
        settled.as_deref(),
        Some(checks::pending_flakes_mark(&conn).unwrap().as_str())
    );

    // Nothing new: the pass returns at once and leaves the mark alone.
    let idle = flaky::handle(&mut conn, &rules, clock.now()).unwrap();
    assert!(idle.filed.is_empty() && idle.switched_off.is_empty());
    assert_eq!(meta::mark(&conn, flaky::MARK).unwrap(), settled);

    // A pending flake that the stored mark already covers is not read: the scan did not run.
    checks::record_flaky(&conn, &report("rust:b", "bbbb", "m-1:run-2"), clock.now()).unwrap();
    let covered = checks::pending_flakes_mark(&conn).unwrap();
    meta::set_mark(&conn, flaky::MARK, &covered).unwrap();
    let skipped = flaky::handle(&mut conn, &rules, clock.now()).unwrap();
    assert!(skipped.filed.is_empty());
    assert_eq!(unfiled(&conn), 1);

    // A flake the mark does not cover is handled on the next pass.
    checks::record_flaky(&conn, &report("rust:b", "cccc", "m-1:run-3"), clock.now()).unwrap();
    let handled = flaky::handle(&mut conn, &rules, clock.now()).unwrap();
    assert_eq!(handled.filed.len(), 1);
    assert_eq!(unfiled(&conn), 0);
}

#[test]
fn a_pass_with_no_new_fix_outcome_skips_the_scan_and_a_new_one_is_handled() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let rules = Rules::default();
    list_check(&mut conn, "rust:a");
    list_check(&mut conn, "rust:b");

    // One test-only close is acknowledged without a ticket.
    add_close(&conn, 1, "rust:a", clock.now());
    let first = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert!(first.filed.is_empty());
    // Acknowledging the outcome changed what the mark counts, so the next pass reads once more
    // and then keeps the settled mark.
    let settle = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert!(settle.filed.is_empty());
    let settled = meta::mark(&conn, invalid_checks::REGRESSIONS_MARK).unwrap();
    assert_eq!(
        settled.as_deref(),
        Some(fix_outcomes::pending_remedy_mark(&conn).unwrap().as_str())
    );

    let idle = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert!(idle.filed.is_empty() && idle.switched_off.is_empty());
    assert_eq!(
        meta::mark(&conn, invalid_checks::REGRESSIONS_MARK).unwrap(),
        settled
    );

    // An outcome that the stored mark already covers is not read: the scan did not run.
    add_close(&conn, 2, "rust:a", clock.now());
    let covered = fix_outcomes::pending_remedy_mark(&conn).unwrap();
    meta::set_mark(&conn, invalid_checks::REGRESSIONS_MARK, &covered).unwrap();
    let skipped = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert!(skipped.filed.is_empty());

    // One the mark does not cover is handled on the next pass, together with the covered one.
    add_close(&conn, 3, "rust:a", clock.now());
    let handled = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert_eq!(handled.filed.len(), 2);
}

fn add_outcome(conn: &Connection, seq: i64, outcome: &str, ticket: &str, at: Timestamp) {
    conn.execute(
        "INSERT INTO check_fix_outcomes
            (close_seq, check_name, ticket, at, outcome, source, first_bad, fixing_commit,
             remedy_ticket)
         VALUES (?1, 'rust:a', ?2, ?3, ?4, 'regression', ?5, ?6,
                 CASE WHEN ?4 = 'test-only' THEN '' END)",
        params![
            seq,
            ticket,
            at.to_string(),
            outcome,
            format!("bad{seq}"),
            format!("fix{seq}")
        ],
    )
    .unwrap();
}

fn tickets_filed(conn: &Connection) -> Vec<String> {
    let mut query = conn
        .prepare("SELECT body FROM tickets ORDER BY id")
        .unwrap();
    query
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn only_a_second_test_only_close_in_thirty_days_files_and_names_both() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let rules = Rules::default();
    list_check(&mut conn, "rust:a");
    let now = clock.now();
    let day = 86_400.0;

    // A harness close is acknowledged and neither files nor counts toward a pattern.
    add_outcome(&conn, 1, "harness", "HARN1", now.plus_seconds(-day));
    // A test-only close older than the window does not count either.
    add_outcome(
        &conn,
        2,
        "test-only",
        "OLD01",
        now.plus_seconds(-31.0 * day),
    );
    add_outcome(&conn, 3, "test-only", "REG01", now.plus_seconds(-2.0 * day));
    let first = invalid_checks::regressions(&mut conn, &rules, now).unwrap();
    assert!(first.filed.is_empty(), "closes 2 and 3 are each alone");

    add_outcome(&conn, 4, "test-only", "REG02", now.plus_seconds(-day));
    let second = invalid_checks::regressions(&mut conn, &rules, now).unwrap();
    assert_eq!(second.filed.len(), 1);
    let bodies = tickets_filed(&conn);
    let body = bodies.last().unwrap();
    for text in ["REG02", "bad4", "fix4", "REG01", "bad3", "fix3"] {
        assert!(body.contains(text), "{text} missing from {body}");
    }
}
