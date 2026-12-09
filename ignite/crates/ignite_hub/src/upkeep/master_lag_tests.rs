//! Tests for six-hour master-lag escalation during regression chains and keeping master-lag
//! tickets open until `master` catches up.

use rusqlite::params;

use ignite_core::config::Os;
use ignite_core::fakes::FakeClock;
use ignite_core::ids::{CheckName, Commit, InputHash, MachineId};
use ignite_core::protocol::hub::{ResultKey, TipFailure, TipState, TipVerified};
use ignite_core::protocol::tickets::{Status, TicketType};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, tickets, tips};

use super::clearing;
use super::filing::Change;
use super::freeze::FREEZE_SECONDS;
use super::justiciar::{self, LABEL, MASTER_LAG_SECONDS, MASTER_LAG_SUBJECT};
use super::signature::Signature;
use super::tests::{apply, create, start};

fn landing(conn: &mut rusqlite::Connection, clock: &FakeClock) -> String {
    let landed = apply(
        conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), landed[0]],
    )
    .unwrap();
    landed[0].clone()
}

fn file_regression(
    conn: &mut rusqlite::Connection,
    clock: &FakeClock,
    check: &str,
    first_bad: &str,
) -> String {
    let ids = apply(
        conn,
        vec![create(
            &format!("{check} fails"),
            TicketType::Bug,
            None,
            &[],
        )],
        clock.now(),
    );
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES (?1, ?2, ?3, '0000001', 'open')",
        params![check, ids[0], first_bad],
    )
    .unwrap();
    ids[0].clone()
}

fn record_failed_tip(
    conn: &mut rusqlite::Connection,
    clock: &FakeClock,
    commit: &str,
    check: &str,
) {
    let commit_id = Commit::new(commit).unwrap();
    tips::seen(conn, commit, clock.now()).unwrap();
    let failure = TipFailure {
        checks: vec![ResultKey {
            check: CheckName::new(check).unwrap(),
            hash: InputHash::new("a".repeat(64)).unwrap(),
            platform: Some(Os::Macos),
        }],
        unverified_commits: vec![commit_id.clone()],
    };
    tips::verified(
        conn,
        &TipVerified {
            commit: commit_id,
            machine: MachineId::new("m-1").unwrap(),
            state: TipState::Failed,
            regression_passes: None,
            regression_absences: None,
            failed_descendant: None,
            failure: Some(failure),
        },
        clock.now(),
    )
    .unwrap();
}

fn master_lag_ticket_id(conn: &rusqlite::Connection) -> Option<String> {
    let key = Signature::of_subject(MASTER_LAG_SUBJECT, LABEL).key();
    conn.query_row(
        "SELECT id FROM tickets
         WHERE json_extract(metadata, '$.ignite_signature') = ?1 AND status != 'closed'
         ORDER BY created_at DESC, id DESC LIMIT 1",
        [key],
        |row| row.get(0),
    )
    .ok()
}

#[test]
fn a_three_hour_stall_with_an_open_regression_only_comments() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(3.0 * 3600.0);
    let regression = file_regression(&mut conn, &clock, "rust:alpha", "aaaa111");

    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].ticket, regression);
    assert_eq!(filed[0].change, Change::Commented);
    assert_eq!(master_lag_ticket_id(&conn), None);
}

#[test]
fn a_seven_hour_stall_with_an_open_regression_files_master_lag_with_failed_tip_chain() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let stuck_landing = landing(&mut conn, &clock);

    clock.advance(3600.0);
    let first_regression = file_regression(&mut conn, &clock, "rust:alpha", "aaaa111");
    record_failed_tip(&mut conn, &clock, "aaaa111", "rust:alpha");
    conn.execute(
        "UPDATE tickets SET status = 'closed', closed_at = ?1, landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), first_regression],
    )
    .unwrap();

    clock.advance(3.0 * 3600.0);
    let second_regression = file_regression(&mut conn, &clock, "rust:beta", "bbbb222");
    record_failed_tip(&mut conn, &clock, "bbbb222", "rust:beta");

    // Advance to 7 hours total lag while `second_regression` is open and actively claimed.
    clock.advance(3.0 * 3600.0);
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = 'w1', updated_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), second_regression],
    )
    .unwrap();

    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    let lag_id = master_lag_ticket_id(&conn).expect("seven-hour stall must file master-lag");
    assert!(
        filed
            .iter()
            .any(|entry| entry.ticket == lag_id && entry.change == Change::Created),
        "{filed:?}"
    );
    let lag = tickets::load(&conn, &lag_id).unwrap().unwrap();
    assert!(lag.body.contains(&stuck_landing), "{}", lag.body);
    assert!(lag.body.contains("aaaa111"), "{}", lag.body);
    assert!(lag.body.contains("bbbb222"), "{}", lag.body);
    assert!(lag.body.contains("rust:alpha"), "{}", lag.body);
    assert!(lag.body.contains("rust:beta"), "{}", lag.body);
    assert!(lag.body.contains(&first_regression), "{}", lag.body);
    assert!(lag.body.contains(&second_regression), "{}", lag.body);
}

#[test]
fn a_six_hour_stall_files_master_lag_even_while_a_regression_fix_awaits_verification() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);

    clock.advance(FREEZE_SECONDS + 60.0);
    let regression = file_regression(&mut conn, &clock, "rust:gamma", "cccc333");
    record_failed_tip(&mut conn, &clock, "cccc333", "rust:gamma");
    conn.execute(
        "UPDATE tickets SET status = 'closed', closed_at = ?1, landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), regression],
    )
    .unwrap();

    clock.advance(30.0);
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    let lag_id = master_lag_ticket_id(&conn).expect("six-hour stall must bypass verification wait");
    assert!(
        filed
            .iter()
            .any(|entry| entry.ticket == lag_id && entry.change == Change::Created),
        "{filed:?}"
    );
}

#[test]
fn held_open_master_lag_ticket_closes_once_master_holds_its_landing() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let stuck_landing = landing(&mut conn, &clock);

    clock.advance(MASTER_LAG_SECONDS + 60.0);
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    let lag_id = filed[0].ticket.clone();
    assert!(justiciar::holds_open(&conn, &lag_id).unwrap());

    // Simulate a landing under the master-lag ticket that left it open and released.
    conn.execute(
        "UPDATE tickets SET status = 'open', assignee = NULL, landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), lag_id],
    )
    .unwrap();
    assert!(
        clearing::close_cleared(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        tickets::load(&conn, &lag_id).unwrap().unwrap().status,
        Status::Open
    );

    // Once `master` verifies past the named landing, upkeep closes the held-open ticket.
    clock.advance(60.0);
    tips::seen(&conn, "dddd444", clock.now()).unwrap();
    conn.execute(
        "UPDATE tips SET state = 'verified', verified = ?1 WHERE commit_sha = 'dddd444'",
        [clock.now().to_string()],
    )
    .unwrap();
    assert!(!justiciar::holds_open(&conn, &lag_id).unwrap());
    let closed = clearing::close_cleared(&mut conn, clock.now()).unwrap();
    assert_eq!(closed, vec![lag_id.clone()]);
    let loaded = tickets::load(&conn, &lag_id).unwrap().unwrap();
    assert_eq!(loaded.status, Status::Closed);
    assert!(
        loaded
            .close_reason
            .as_deref()
            .is_some_and(|reason| reason.contains(&stuck_landing)),
        "{:?}",
        loaded.close_reason
    );
}

#[test]
fn diagnosed_master_lag_ticket_closes_after_catch_up_without_a_fix_of_its_own() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let stuck_landing = landing(&mut conn, &clock);
    clock.advance(MASTER_LAG_SECONDS + 60.0);
    let lag = justiciar::master_lag(&mut conn, clock.now())
        .unwrap()
        .remove(0)
        .ticket;
    let ticket = tickets::load(&conn, &lag).unwrap().unwrap();
    let metadata = serde_json::json!({
        justiciar::DIAGNOSIS_KEY: justiciar::diagnose_release(&conn, &ticket, clock.now())
            .unwrap()
            .unwrap(),
    });
    conn.execute(
        "UPDATE tickets SET metadata = json_patch(metadata, ?1) WHERE id = ?2",
        params![metadata.to_string(), lag],
    )
    .unwrap();
    let ticket = tickets::load(&conn, &lag).unwrap().unwrap();
    assert!(!justiciar::parked_master_lag(&conn, &ticket, clock.now()).unwrap());
    assert!(
        clearing::close_cleared(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    clock.advance(60.0);
    tips::verified(
        &conn,
        &TipVerified {
            commit: "dddd444".parse().unwrap(),
            machine: "m-1".parse().unwrap(),
            state: TipState::Verified,
            regression_passes: None,
            regression_absences: None,
            failed_descendant: None,
            failure: None,
        },
        clock.now(),
    )
    .unwrap();
    assert!(justiciar::parked_master_lag(&conn, &ticket, clock.now()).unwrap());
    assert_eq!(
        clearing::close_cleared(&mut conn, clock.now()).unwrap(),
        vec![lag.clone()]
    );
    let closed = tickets::load(&conn, &lag).unwrap().unwrap();
    assert_eq!(closed.status, Status::Closed);
    assert!(closed.landed_at.is_none());
    assert!(closed.close_reason.unwrap().contains(&stuck_landing));
}

/// A stream of regressions, each fixed within two hours of the last, kept the wait for a fix to
/// be verified running for the whole of a six-hour stall, so no master-lag ticket was filed
/// before the landings freeze. Past four hours, the stall files one whatever the regressions do.
#[test]
fn a_chain_of_regression_fixes_stops_holding_back_master_lag_after_four_hours() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);

    let commits = ["aaaa111", "bbbb222", "cccc333", "dddd444"];
    for (n, commit) in commits.iter().enumerate() {
        clock.advance(3600.0);
        let check = format!("rust:check{n}");
        let regression = file_regression(&mut conn, &clock, &check, commit);
        record_failed_tip(&mut conn, &clock, commit, &check);
        clock.advance(60.0);
        conn.execute(
            "UPDATE tickets SET status = 'closed', closed_at = ?1, landed_at = ?1 WHERE id = ?2",
            params![clock.now().to_string(), regression],
        )
        .unwrap();
        conn.execute(
            "UPDATE regressions SET state = 'closed' WHERE ticket = ?1",
            [&regression],
        )
        .unwrap();
        let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
        if n < 3 {
            assert_eq!(
                master_lag_ticket_id(&conn),
                None,
                "hour {}: {filed:?}",
                n + 1
            );
        }
    }
    clock.advance(60.0);
    justiciar::master_lag(&mut conn, clock.now()).unwrap();
    let lag_id = master_lag_ticket_id(&conn).expect("a four-hour stall must file master-lag");
    let lag = tickets::load(&conn, &lag_id).unwrap().unwrap();
    assert!(lag.body.contains("dddd444"), "{}", lag.body);
}
