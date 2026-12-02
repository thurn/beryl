//! A switched-off regression check always has an open ticket that holds it: its regression
//! ticket stays open while it is off, and upkeep files one for a check that has none.

use ignite_core::fakes::FakeClock;
use ignite_core::protocol::hub::CheckState;
use ignite_core::protocol::tickets::{Operation, Status, TicketType};
use ignite_core::traits::Clock;
use ignite_store::hub::check_state::{self, Switch};
use ignite_store::hub::{self, checks, rows, tickets, tips};
use rusqlite::{Connection, params};

use super::Upkeep;
use super::tests::{apply, create, list_check, start};

fn switch_off(conn: &Connection, check: &str, note: &str, clock: &FakeClock) {
    check_state::switch(
        conn,
        &Switch {
            check,
            state: CheckState::Off,
            actor: "ignite-upkeep",
            machine: "hub",
            note,
            ticket: None,
            at: clock.now(),
        },
    )
    .unwrap();
}

fn ticket(conn: &mut Connection, title: &str, clock: &FakeClock) -> String {
    apply(
        conn,
        vec![create(title, TicketType::Bug, None, &[])],
        clock.now(),
    )
    .remove(0)
}

fn close(conn: &mut Connection, id: &str, clock: &FakeClock) {
    apply(
        conn,
        vec![Operation::Close {
            id: id.to_owned(),
            reason: "closed".to_owned(),
            include_ready: false,
        }],
        clock.now(),
    );
}

fn regression(conn: &Connection, check: &str, ticket: &str, state: &str) {
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state, platform)
         VALUES (?1, ?2, 'bbbb', 'aaaa', ?3, 'linux')",
        params![check, ticket, state],
    )
    .unwrap();
}

fn verified_tip(conn: &Connection, commit: &str, passes: &str, clock: &FakeClock) {
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, verified, state, regression_passes)
         VALUES (?1, ?2, ?2, 'verified', ?3)",
        params![commit, clock.now().to_string(), passes],
    )
    .unwrap();
}

fn pass(conn: &mut Connection, clock: &FakeClock) -> super::UpkeepReport {
    Upkeep::new(None).unwrap().pass(conn, clock.now()).unwrap()
}

fn holder(conn: &Connection, check: &str) -> Option<String> {
    tips::open_regressions(conn)
        .unwrap()
        .into_iter()
        .find(|(name, _)| name == check)
        .map(|(_, ticket)| ticket)
}

/// A regression ticket that closed while one of its checks was off left that check with no
/// ticket, and no landing could switch it back on.
#[test]
fn a_regression_ticket_stays_open_while_one_of_its_checks_is_switched_off() {
    let mut conn = hub::open_in_memory().unwrap();
    let clock = start();
    list_check(&mut conn, "rust:one");
    list_check(&mut conn, "counts:rollouts");
    let id = ticket(&mut conn, "Regression", &clock);
    regression(&conn, "rust:one", &id, tips::OPEN);
    regression(&conn, "counts:rollouts", &id, tips::OPEN);
    switch_off(&conn, "counts:rollouts", "", &clock);
    clock.advance(60.0);
    let pass_of_one = format!(
        r#"[{{"check":"rust:one","hash":"{}","platform":"linux"}}]"#,
        "a".repeat(64)
    );
    verified_tip(&conn, "cccc", &pass_of_one, &clock);

    let report = pass(&mut conn, &clock);

    assert!(report.tickets_closed.is_empty(), "{report:?}");
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    assert_eq!(
        tickets::load(&conn, &id).unwrap().unwrap().status,
        Status::Open
    );
    assert_eq!(holder(&conn, "counts:rollouts"), Some(id.clone()));

    // Once the landing of the ticket switches the check on, the next verified tip that
    // passes both checks closes it.
    check_state::switch(
        &conn,
        &Switch {
            check: "counts:rollouts",
            state: CheckState::On,
            actor: "worker",
            machine: "m-1",
            note: "switched on by the landing that fixed it",
            ticket: Some(&id),
            at: clock.now(),
        },
    )
    .unwrap();
    clock.advance(60.0);
    let both = format!(
        r#"[{{"check":"rust:one","hash":"{h}","platform":"linux"}},{{"check":"counts:rollouts","hash":"{h}","platform":"linux"}}]"#,
        h = "a".repeat(64)
    );
    verified_tip(&conn, "dddd", &both, &clock);
    assert_eq!(pass(&mut conn, &clock).tickets_closed, [id]);
}

#[test]
fn upkeep_files_a_regression_ticket_for_each_switched_off_check_no_open_ticket_holds() {
    let mut conn = hub::open_in_memory().unwrap();
    let clock = start();
    for check in [
        "counts:rollouts",
        "counts:attachments",
        "rust:held",
        "rust:quarantined",
        "rust:deleted",
    ] {
        list_check(&mut conn, check);
        let note = if check == "counts:attachments" {
            "Held master back since noon."
        } else {
            ""
        };
        switch_off(&conn, check, note, &clock);
    }
    checks::upsert(
        &mut conn,
        &[rows::Check {
            name: "explore:fuzz".to_owned(),
            family: "explore".to_owned(),
            kind: "exploration".to_owned(),
            state: "off".to_owned(),
            check_group: "group".to_owned(),
        }],
    )
    .unwrap();
    // Its regression ticket closed while it was off.
    let closed = ticket(&mut conn, "Regression", &clock);
    regression(&conn, "counts:rollouts", &closed, tips::FIXED);
    close(&mut conn, &closed, &clock);
    // An open regression ticket holds this one.
    let open = ticket(&mut conn, "Regression", &clock);
    regression(&conn, "rust:held", &open, tips::OPEN);
    // An open flaky investigation holds this one.
    let flaky = ticket(&mut conn, "Investigate flaky checks", &clock);
    conn.execute(
        "INSERT INTO check_fix_outcomes
           (close_seq, check_name, ticket, at, outcome, source, remedy_ticket)
         VALUES (1, 'rust:quarantined', 'old', ?1, 'test-only', 'regression', ?2)",
        params![clock.now().to_string(), flaky],
    )
    .unwrap();
    // A landing deleted this one.
    regression(&conn, "rust:deleted", &closed, tips::RETIRED);
    verified_tip(&conn, "eeee", "[]", &clock);

    let filed = pass(&mut conn, &clock).tickets_filed;

    assert_eq!(filed.len(), 2, "{filed:?}");
    let attachments = holder(&conn, "counts:attachments").expect("filed");
    let rollouts = holder(&conn, "counts:rollouts").expect("filed");
    assert_eq!(filed, [attachments.clone(), rollouts.clone()]);
    let attachments = tickets::load(&conn, &attachments).unwrap().unwrap();
    assert_eq!(attachments.status, Status::Open);
    assert!(attachments.labels.contains(&"regression".to_owned()));
    assert!(attachments.labels.contains(&"check:counts".to_owned()));
    let body = attachments.body;
    assert!(body.contains("Held master back since noon."), "{body}");
    assert!(body.contains("Do not switch it on yourself"), "{body}");
    // A check with no regression gets one at the newest tip.
    let (first_bad, last_good): (String, String) = conn
        .query_row(
            "SELECT first_bad, last_good FROM regressions WHERE check_name = 'counts:attachments'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((first_bad.as_str(), last_good.as_str()), ("eeee", "eeee"));
    // A check that had a regression keeps its platform.
    let rollouts = tickets::load(&conn, &rollouts).unwrap().unwrap();
    assert_eq!(
        rollouts.needs_os.map(ignite_core::config::Os::as_str),
        Some("linux")
    );
    assert_eq!(holder(&conn, "rust:held"), Some(open));
    assert_eq!(holder(&conn, "rust:quarantined"), None);
    assert_eq!(holder(&conn, "rust:deleted"), None);

    assert!(
        pass(&mut conn, &clock).tickets_filed.is_empty(),
        "each check is held now"
    );
}
