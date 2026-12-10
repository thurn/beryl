//! `POST /landed` switching on the landing ticket's own switched-off regression checks that its
//! gate ran and passed.

use ignite_core::protocol::hub::CheckState;
use ignite_core::protocol::tickets::Status;
use ignite_store::hub::{check_state, checks, rows};

use super::closing::{RETIRED_BY_LANDING, SWITCHED_ON};
use super::tests::{at, claim, file, landed, open, post, start};

/// Workers once switched such a check on before landing its fix, and every tip round without
/// the fix then failed it again. The landing now asks the hub to switch it on.
#[test]
fn a_landing_switches_on_its_own_off_checks_and_leaves_other_off_checks_alone() {
    let mut conn = open();
    let ids = file(&mut conn, &[("fix a", &[], &[]), ("fix b", &[], &[])]);
    let (mine, other) = (ids[0].as_str(), ids[1].as_str());
    let names = ["unit:a", "unit:b", "unit:c"];
    let rows: Vec<rows::Check> = names
        .iter()
        .map(|name| rows::Check {
            name: (*name).to_owned(),
            family: "unit".to_owned(),
            kind: "regression".to_owned(),
            state: "off".to_owned(),
            check_group: "group".to_owned(),
        })
        .collect();
    checks::upsert(&mut conn, &rows).unwrap();
    // `unit:a` and `unit:c` are `mine`'s regressions, `unit:b` is `other`'s.
    for (check, ticket) in [("unit:a", mine), ("unit:b", other), ("unit:c", mine)] {
        conn.execute(
            "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
             VALUES (?1, ?2, 'b1', 'a1', 'open')",
            [check, ticket],
        )
        .unwrap();
    }
    assert_eq!(
        post(&mut conn, "/claims", &claim(mine, "local_a"), start()).0,
        200
    );
    // The gate passed `unit:a`; `unit:b` is named too, but another ticket holds it.
    let mut body = landed(mine, "local_a", "fixed a");
    body["switch_on"] = serde_json::json!(["unit:a", "unit:b"]);

    let (status, reply) = post(&mut conn, "/landed", &body, at(1.0));

    assert_eq!(status, 200, "{reply}");
    let state = |check: &str| check_state::state(&conn, check).unwrap();
    assert_eq!(state("unit:a"), Some(CheckState::On));
    assert_eq!(
        state("unit:b"),
        Some(CheckState::Off),
        "another ticket's check"
    );
    assert_eq!(
        state("unit:c"),
        Some(CheckState::Off),
        "the gate did not pass it"
    );
    let (actor, machine, note, ticket): (String, String, String, String) = conn
        .query_row(
            "SELECT actor, machine, note, ticket FROM check_state_changes
             WHERE check_name = 'unit:a' AND state = 'on'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        (
            actor.as_str(),
            machine.as_str(),
            note.as_str(),
            ticket.as_str()
        ),
        ("local_a", "m-1", SWITCHED_ON, mine)
    );
}

#[test]
fn a_landing_retires_its_own_deleted_check_separately_from_passing() {
    let mut conn = open();
    let ids = file(&mut conn, &[("delete test", &[], &[]), ("other", &[], &[])]);
    let (mine, other) = (ids[0].as_str(), ids[1].as_str());
    let rows: Vec<rows::Check> = ["unit:deleted", "unit:other"]
        .iter()
        .map(|name| rows::Check {
            name: (*name).to_owned(),
            family: "unit".to_owned(),
            kind: "regression".to_owned(),
            state: "off".to_owned(),
            check_group: "group".to_owned(),
        })
        .collect();
    checks::upsert(&mut conn, &rows).unwrap();
    for (check, ticket) in [("unit:deleted", mine), ("unit:other", other)] {
        conn.execute(
            "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
             VALUES (?1, ?2, 'b1', 'a1', 'open')",
            [check, ticket],
        )
        .unwrap();
    }
    // Seed a historical failure result that must be preserved.
    conn.execute(
        "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at, last_lookup)
         VALUES ('unit:deleted', 'h1', '', 'fail', 'm-1', 1, '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z')",
        [],
    )
    .unwrap();
    assert_eq!(
        post(&mut conn, "/claims", &claim(mine, "local_a"), start()).0,
        200
    );
    let mut body = landed(mine, "local_a", "remove obsolete test");
    body["retire"] = serde_json::json!(["unit:deleted", "unit:other"]);

    let (status, reply) = post(&mut conn, "/landed", &body, at(1.0));

    assert_eq!(status, 200, "{reply}");
    let reg_state = |check: &str| -> String {
        conn.query_row(
            "SELECT state FROM regressions WHERE check_name = ?1",
            [check],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert_eq!(reg_state("unit:deleted"), ignite_store::hub::tips::RETIRED);
    assert_eq!(reg_state("unit:other"), ignite_store::hub::tips::OPEN);
    assert_eq!(
        check_state::state(&conn, "unit:deleted").unwrap(),
        Some(CheckState::On)
    );
    assert_eq!(
        check_state::state(&conn, "unit:other").unwrap(),
        Some(CheckState::Off)
    );
    let (actor, evidence, note): (String, String, String) = conn
        .query_row(
            "SELECT actor, evidence, note FROM check_retirements WHERE check_name = 'unit:deleted'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (actor.as_str(), evidence.as_str(), note.as_str()),
        ("local_a", "candidate-listing", "remove obsolete test")
    );
    let switch_note: String = conn
        .query_row(
            "SELECT note FROM check_state_changes WHERE check_name = 'unit:deleted' AND state = 'on'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(switch_note, RETIRED_BY_LANDING);
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(
        count("SELECT count(*) FROM results WHERE check_name = 'unit:deleted'"),
        1
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM results WHERE check_name = 'unit:deleted' AND outcome = 'pass'"
        ),
        0
    );
    assert_eq!(
        count("SELECT count(*) FROM check_fix_outcomes WHERE check_name = 'unit:deleted'"),
        0
    );
    assert!(
        ignite_store::hub::tips::open_regressions(&conn)
            .unwrap()
            .into_iter()
            .all(|(check, _)| check != "unit:deleted")
    );
}

/// A regression ticket once held checks of eight landings, and its fix for the first could land
/// only after every other check passed. A landing whose gate found some of the ticket's checks
/// failing at its base as well now lands; the hub switches on what it fixed and releases the
/// ticket, with a comment naming the checks still failing, instead of closing it.
#[test]
fn a_landing_with_checks_still_failing_releases_its_ticket_instead_of_closing_it() {
    let mut conn = open();
    let ids = file(&mut conn, &[("fix a", &[], &[])]);
    let mine = ids[0].as_str();
    let rows: Vec<rows::Check> = ["unit:a", "unit:d"]
        .iter()
        .map(|name| rows::Check {
            name: (*name).to_owned(),
            family: "unit".to_owned(),
            kind: "regression".to_owned(),
            state: "off".to_owned(),
            check_group: "group".to_owned(),
        })
        .collect();
    checks::upsert(&mut conn, &rows).unwrap();
    for check in ["unit:a", "unit:d"] {
        conn.execute(
            "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
             VALUES (?1, ?2, 'b1', 'a1', 'open')",
            [check, mine],
        )
        .unwrap();
    }
    assert_eq!(
        post(&mut conn, "/claims", &claim(mine, "local_a"), start()).0,
        200
    );
    let mut body = landed(mine, "local_a", "fixed a");
    body["switch_on"] = serde_json::json!(["unit:a"]);
    body["still_failing"] = serde_json::json!(["unit:d"]);

    let (status, reply) = post(&mut conn, "/landed", &body, at(1.0));

    assert_eq!(status, 200, "{reply}");
    let ticket = ignite_store::hub::tickets::load(&conn, mine)
        .unwrap()
        .unwrap();
    assert_eq!(ticket.status, Status::Open);
    assert_eq!(ticket.assignee, None);
    assert!(ticket.landed.is_some());
    let comments = ignite_store::hub::tickets::comments(&conn, mine).unwrap();
    let last = &comments.last().unwrap().text;
    assert!(last.contains("still fail"), "{last}");
    assert!(last.contains("unit:d"), "{last}");
    let state = |check: &str| check_state::state(&conn, check).unwrap();
    assert_eq!(state("unit:a"), Some(CheckState::On));
    assert_eq!(state("unit:d"), Some(CheckState::Off));
    assert!(
        ignite_store::hub::tips::open_regressions(&conn)
            .unwrap()
            .contains(&("unit:d".to_owned(), mine.to_owned()))
    );
    // A repeat of the landing answers as the first did and leaves the ticket open.
    let (status, reply) = post(&mut conn, "/landed", &body, at(2.0));
    assert_eq!(status, 200, "{reply}");
    let ticket = ignite_store::hub::tickets::load(&conn, mine)
        .unwrap()
        .unwrap();
    assert_eq!(ticket.status, Status::Open);
}

/// On 2026-12-10 a hanging check was added to a regression ticket and switched off about a
/// minute before that ticket's landing for another check pushed. The landing's gate never ran
/// the new check, the ticket closed, and the check stayed off with no open ticket owning it, so
/// no tip could fail it and reopen the ticket. Such a landing now releases its ticket instead.
#[test]
fn a_landing_whose_gate_did_not_run_an_off_check_on_its_ticket_releases_the_ticket() {
    let mut conn = open();
    let ids = file(&mut conn, &[("fix a", &[], &[])]);
    let mine = ids[0].as_str();
    let rows: Vec<rows::Check> = ["unit:a", "unit:added"]
        .iter()
        .map(|name| rows::Check {
            name: (*name).to_owned(),
            family: "unit".to_owned(),
            kind: "regression".to_owned(),
            state: "off".to_owned(),
            check_group: "group".to_owned(),
        })
        .collect();
    checks::upsert(&mut conn, &rows).unwrap();
    for check in ["unit:a", "unit:added"] {
        conn.execute(
            "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
             VALUES (?1, ?2, 'b1', 'a1', 'open')",
            [check, mine],
        )
        .unwrap();
    }
    assert_eq!(
        post(&mut conn, "/claims", &claim(mine, "local_a"), start()).0,
        200
    );
    // The gate ran and passed `unit:a`; `unit:added` joined the ticket after the gate began.
    let mut body = landed(mine, "local_a", "fixed a");
    body["switch_on"] = serde_json::json!(["unit:a"]);

    let (status, reply) = post(&mut conn, "/landed", &body, at(1.0));

    assert_eq!(status, 200, "{reply}");
    let ticket = ignite_store::hub::tickets::load(&conn, mine)
        .unwrap()
        .unwrap();
    assert_eq!(ticket.status, Status::Open);
    assert_eq!(ticket.assignee, None);
    let comments = ignite_store::hub::tickets::comments(&conn, mine).unwrap();
    let last = &comments.last().unwrap().text;
    assert!(last.contains("did not run"), "{last}");
    assert!(last.contains("unit:added"), "{last}");
    assert!(!last.contains("unit:a,"), "{last}");
    let state = |check: &str| check_state::state(&conn, check).unwrap();
    assert_eq!(state("unit:a"), Some(CheckState::On));
    assert_eq!(state("unit:added"), Some(CheckState::Off));
}
