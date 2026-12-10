//! Tests of tips, their claims, regressions and landed commits.

use super::*;
use crate::hub;
use ignite_core::ids::{CheckName, Commit, MachineId, TicketId};
use ignite_core::tipround::{TipCandidate, TipCandidateUpdate};

fn at(seconds: f64) -> Timestamp {
    Timestamp::from_millis(0).plus_seconds(seconds)
}

fn claim_by(machine: &str, batch: u32) -> TipClaim {
    TipClaim {
        commit: Commit::new("abcd").unwrap(),
        family: "rust".to_owned(),
        batch,
        machine: MachineId::new(machine).unwrap(),
        sole: false,
    }
}

fn tip_state(conn: &Connection) -> (String, Option<String>) {
    conn.query_row(
        "SELECT state, verified FROM tips WHERE commit_sha = 'abcd'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

fn report(first_bad: &str) -> RegressionReport {
    RegressionReport {
        check: CheckName::new("rust:a").unwrap(),
        first_bad: Commit::new(first_bad).unwrap(),
        last_good: Commit::new("0000").unwrap(),
        caused_by: Some(TicketId::new("t.1").unwrap()),
        output: "boom".to_owned(),
        suspects: Vec::new(),
        platform: None,
        search: None,
        found_by: ignite_core::protocol::hub::FoundBy::TipVerification,
        detected_at: None,
    }
}

fn regression_row(conn: &Connection) -> (String, String, String) {
    conn.query_row(
        "SELECT ticket, first_bad, state FROM regressions WHERE check_name = 'rust:a'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .unwrap()
}

fn land(conn: &Connection, ticket: &str, at: &str, commits: &[&str]) {
    conn.execute(
        "INSERT INTO tickets (id, title, status, created_at, created_by, updated_at, version,
                              landed_at, landed)
         VALUES (?1, ?1, 'closed', ?2, 't', ?2, 0, ?2, ?3)",
        params![
            ticket,
            at,
            serde_json::json!({ "commits": commits, "files": [], "note": "" }).to_string()
        ],
    )
    .unwrap();
}

#[test]
fn each_commit_is_named_by_the_ticket_that_landed_it() {
    let conn = hub::open_in_memory().unwrap();
    land(&conn, "t.1", "2026-11-01T00:00:00.000Z", &["aaaa", "bbbb"]);
    land(&conn, "t.2", "2026-11-02T00:00:00.000Z", &["cccc"]);
    // A commit landed again by a later ticket belongs to the later one.
    land(&conn, "t.3", "2026-11-03T00:00:00.000Z", &["bbbb"]);
    let asked: Vec<Commit> = ["cccc", "dddd", "aaaa", "bbbb"]
        .iter()
        .map(|c| Commit::new(*c).unwrap())
        .collect();

    let found: Vec<(String, String)> = landed_commits(&conn, &asked)
        .unwrap()
        .into_iter()
        .map(|l| (l.commit.to_string(), l.ticket.to_string()))
        .collect();

    let expected = [("cccc", "t.2"), ("aaaa", "t.1"), ("bbbb", "t.3")];
    assert_eq!(
        found,
        expected.map(|(c, t)| (c.to_owned(), t.to_owned())).to_vec()
    );
}

/// A landing by verdict records the base its gate passed on when it pushed its change
/// replayed onto a newer tip, and tip verification reads it back with the commit's ticket.
#[test]
fn a_replayed_landing_is_named_with_its_gated_base() {
    let conn = hub::open_in_memory().unwrap();
    land(&conn, "t.1", "2026-11-01T00:00:00.000Z", &["aaaa"]);
    conn.execute(
        "UPDATE tickets SET landed = json_set(landed, '$.gated_base', 'dddd') WHERE id = 't.1'",
        [],
    )
    .unwrap();
    land(&conn, "t.2", "2026-11-02T00:00:00.000Z", &["bbbb"]);
    let asked: Vec<Commit> = ["aaaa", "bbbb"]
        .iter()
        .map(|c| Commit::new(*c).unwrap())
        .collect();

    let bases: Vec<Option<String>> = landed_commits(&conn, &asked)
        .unwrap()
        .into_iter()
        .map(|l| l.gated_base.map(|base| base.to_string()))
        .collect();

    assert_eq!(bases, [Some("dddd".to_owned()), None]);
}

#[test]
fn a_claim_excludes_other_machines_until_it_expires_and_then_is_taken() {
    let conn = hub::open_in_memory().unwrap();
    let first = claim(&conn, &claim_by("m-1", 0), at(0.0)).unwrap();
    assert!(first.granted);
    assert_eq!(first.expires_at, Some(at(CLAIM_SECONDS)));

    // Another machine is refused, and told when the claim ends; other batches and
    // families are separate claims.
    let refused = claim(&conn, &claim_by("m-2", 0), at(CLAIM_SECONDS - 1.0)).unwrap();
    assert!(!refused.granted);
    assert_eq!(refused.expires_at, Some(at(CLAIM_SECONDS)));
    assert!(claim(&conn, &claim_by("m-2", 1), at(1.0)).unwrap().granted);
    let mut other_family = claim_by("m-2", 0);
    other_family.family = "ui".to_owned();
    assert!(claim(&conn, &other_family, at(1.0)).unwrap().granted);

    // After the expiry the other machine takes it, and now the first is refused.
    let taken = claim(&conn, &claim_by("m-2", 0), at(CLAIM_SECONDS)).unwrap();
    assert!(taken.granted);
    assert_eq!(taken.expires_at, Some(at(2.0 * CLAIM_SECONDS)));
    assert!(
        !claim(&conn, &claim_by("m-1", 0), at(CLAIM_SECONDS + 1.0))
            .unwrap()
            .granted
    );
}

/// A sole claim is refused while another machine holds any batch of the family at the tip, and
/// granted once that machine's claims expire, so a machine that stops does not keep its
/// family's work from another.
#[test]
fn a_sole_claim_waits_for_the_machine_already_on_the_family() {
    let conn = hub::open_in_memory().unwrap();
    assert!(claim(&conn, &claim_by("m-1", 0), at(0.0)).unwrap().granted);
    let sole = |machine: &str, batch: u32| TipClaim {
        sole: true,
        ..claim_by(machine, batch)
    };

    let refused = claim(&conn, &sole("m-2", 1), at(1.0)).unwrap();
    assert!(!refused.granted);
    assert_eq!(refused.builder, Some(MachineId::new("m-1").unwrap()));
    assert_eq!(refused.expires_at, Some(at(CLAIM_SECONDS)));
    // The machine on the family is not held off by its own claims, and a claim that is not
    // sole still takes a batch nobody holds. Once it has, that machine is on the family too, so
    // its sole claims are granted.
    assert!(claim(&conn, &sole("m-1", 1), at(2.0)).unwrap().granted);
    assert!(claim(&conn, &claim_by("m-2", 2), at(3.0)).unwrap().granted);
    assert!(claim(&conn, &sole("m-2", 4), at(3.0)).unwrap().granted);

    let mut other_tip = sole("m-3", 0);
    other_tip.commit = Commit::new("dcba").unwrap();
    assert!(claim(&conn, &other_tip, at(4.0)).unwrap().granted);

    // Once every claim of the others has expired, a sole claim is granted.
    let later = at(CLAIM_SECONDS + 3.0);
    assert!(claim(&conn, &sole("m-3", 3), later).unwrap().granted);
    assert!(!claim(&conn, &sole("m-1", 5), later).unwrap().granted);
}

#[test]
fn a_machine_renews_its_own_claim() {
    let conn = hub::open_in_memory().unwrap();
    claim(&conn, &claim_by("m-1", 0), at(0.0)).unwrap();
    let renewed = claim(&conn, &claim_by("m-1", 0), at(100.0)).unwrap();
    assert!(renewed.granted);
    assert_eq!(renewed.expires_at, Some(at(100.0 + CLAIM_SECONDS)));
}

#[test]
fn a_stale_round_cannot_replace_the_current_candidate() {
    let mut conn = hub::open_in_memory().unwrap();
    let first = TipCandidate::staging(Commit::new("bbbb").unwrap());
    let earlier = TipCandidate::ancestor(Commit::new("aaaa").unwrap(), first.commit.clone());
    let select = |expected, replacement| TipCandidateUpdate {
        superseding: false,
        expected,
        replacement,
    };
    assert!(update_candidate(&mut conn, &select(None, first.clone()), at(1.0)).unwrap());
    assert!(!update_candidate(&mut conn, &select(None, earlier.clone()), at(2.0)).unwrap());
    assert!(
        update_candidate(
            &mut conn,
            &select(Some(first.clone()), earlier.clone()),
            at(3.0)
        )
        .unwrap()
    );
    assert!(
        !update_candidate(
            &mut conn,
            &select(
                Some(first.clone()),
                TipCandidate {
                    retry_on_new_tip: true,
                    ..first
                }
            ),
            at(4.0),
        )
        .unwrap()
    );
    assert_eq!(candidate(&conn).unwrap(), Some(earlier));
}

/// Tips 49a3e3b and 77fe5b6 stayed `verifying` for hours after a newer tip reached
/// `master`. A finished tip now marks every older unfinished one `superseded`.
#[test]
fn a_finished_tip_supersedes_older_unfinished_ones() {
    let conn = hub::open_in_memory().unwrap();
    seen(&conn, "old1", at(10.0)).unwrap();
    seen(&conn, "old2", at(20.0)).unwrap();
    seen(&conn, "abcd", at(30.0)).unwrap();
    seen(&conn, "newer", at(40.0)).unwrap();
    let done = TipVerified {
        commit: Commit::new("abcd").unwrap(),
        machine: MachineId::new("m-1").unwrap(),
        state: TipState::Verified,
        regression_passes: None,
        regression_absences: None,
        failed_descendant: None,
        failure: None,
    };
    verified(&conn, &done, at(50.0)).unwrap();
    let state = |commit: &str| -> String {
        conn.query_row(
            "SELECT state FROM tips WHERE commit_sha = ?1",
            params![commit],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert_eq!(state("old1"), "superseded");
    assert_eq!(state("old2"), "superseded");
    assert_eq!(state("abcd"), "verified");
    assert_eq!(state("newer"), "seen");
}

#[test]
fn verifying_an_unseen_ancestor_preserves_newer_tips() {
    let conn = hub::open_in_memory().unwrap();
    let failed = TipVerified {
        commit: Commit::new("bbbb").unwrap(),
        machine: MachineId::new("m-1").unwrap(),
        state: TipState::Failed,
        regression_passes: None,
        regression_absences: None,
        failure: None,
        failed_descendant: None,
    };
    verified(&conn, &failed, at(10.0)).unwrap();
    seen(&conn, "cccc", at(20.0)).unwrap();
    verified(
        &conn,
        &TipVerified {
            commit: Commit::new("aaaa").unwrap(),
            state: TipState::Verified,
            regression_passes: Some(Vec::new()),
            regression_absences: None,
            failed_descendant: Some(failed.commit.clone()),
            ..failed
        },
        at(30.0),
    )
    .unwrap();

    let state = |commit: &str| -> (String, String) {
        conn.query_row(
            "SELECT state, seen FROM tips WHERE commit_sha = ?1",
            [commit],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(
        state("aaaa"),
        ("verified".to_owned(), at(9.999).to_string())
    );
    assert_eq!(state("bbbb").0, "failed");
    assert_eq!(state("cccc").0, "seen");
}

#[test]
fn a_tip_goes_from_seen_to_verifying_to_verified() {
    let conn = hub::open_in_memory().unwrap();
    seen(&conn, "abcd", at(10.0)).unwrap();
    assert_eq!(tip_state(&conn), ("seen".to_owned(), None));
    claim(&conn, &claim_by("m-1", 0), at(20.0)).unwrap();
    assert_eq!(tip_state(&conn).0, "verifying");
    // Seeing it again changes nothing.
    seen(&conn, "abcd", at(30.0)).unwrap();
    assert_eq!(tip_state(&conn).0, "verifying");
    let done = TipVerified {
        commit: Commit::new("abcd").unwrap(),
        machine: MachineId::new("m-1").unwrap(),
        state: TipState::Verified,
        regression_passes: None,
        regression_absences: None,
        failed_descendant: None,
        failure: None,
    };
    verified(&conn, &done, at(40.0)).unwrap();
    assert_eq!(
        tip_state(&conn),
        ("verified".to_owned(), Some(at(40.0).to_string()))
    );
    let seen_at: String = conn
        .query_row("SELECT seen FROM tips", [], |row| row.get(0))
        .unwrap();
    assert_eq!(seen_at, at(10.0).to_string());
}

#[test]
fn a_regression_opens_is_fixed_and_reopens_under_the_same_ticket() {
    let conn = hub::open_in_memory().unwrap();
    regression(&conn, &report("1111"), "t.9").unwrap();
    assert_eq!(
        regression_row(&conn),
        ("t.9".to_owned(), "1111".to_owned(), "open".to_owned())
    );

    // Reported again while open: nothing changes, and no second ticket takes over.
    regression(&conn, &report("2222"), "t.10").unwrap();
    assert_eq!(
        regression_row(&conn),
        ("t.9".to_owned(), "1111".to_owned(), "open".to_owned())
    );

    regression_fixed(&conn, "rust:a").unwrap();
    assert_eq!(regression_row(&conn).2, "fixed");

    regression(&conn, &report("3333"), "t.11").unwrap();
    assert_eq!(
        regression_row(&conn),
        ("t.9".to_owned(), "3333".to_owned(), "reopened".to_owned())
    );
}
