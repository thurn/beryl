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

    add_close(&conn, 1, "rust:a", clock.now());
    let first = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert_eq!(first.filed.len(), 1);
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
    add_close(&conn, 2, "rust:b", clock.now());
    let covered = fix_outcomes::pending_remedy_mark(&conn).unwrap();
    meta::set_mark(&conn, invalid_checks::REGRESSIONS_MARK, &covered).unwrap();
    let skipped = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert!(skipped.filed.is_empty());

    // One the mark does not cover is handled on the next pass.
    add_close(&conn, 3, "rust:b", clock.now());
    let handled = invalid_checks::regressions(&mut conn, &rules, clock.now()).unwrap();
    assert_eq!(handled.filed.len(), 2);
}
