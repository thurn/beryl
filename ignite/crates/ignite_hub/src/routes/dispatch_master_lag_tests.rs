//! Drive a diagnosed master-lag alert through release and the next dispatch offer.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::protocol::hub::{ResultKey, TipCheckFailures};
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{TIP_STALL_SECONDS, TipCandidate, TipCandidateUpdate};
use ignite_store::hub::{tickets, tips};

use super::super::queue::view;
use super::super::tests::{
    Parent, at, claim, claim_reserved, file_under, free, open, post, register, release,
};
use crate::upkeep::freeze::FREEZE_SECONDS;
use crate::upkeep::justiciar::{MASTER_LAG_SECONDS, master_lag};

const LAG: f64 = MASTER_LAG_SECONDS + 60.0;
const CANDIDATE: &str = "aaaa111";

fn select(conn: &mut Connection, commit: &str, now: Timestamp) {
    let expected = tips::candidate(conn).unwrap();
    assert!(
        tips::update_candidate(
            conn,
            &TipCandidateUpdate {
                expected,
                replacement: TipCandidate::staging(commit.parse().unwrap()),
            },
            now,
        )
        .unwrap()
    );
}

fn beat(conn: &mut Connection, commit: &str, progress_at: Option<Timestamp>, now: Timestamp) {
    beat_round(conn, commit, "T-1", progress_at, now);
}

fn beat_round(
    conn: &mut Connection,
    commit: &str,
    handle: &str,
    progress_at: Option<Timestamp>,
    now: Timestamp,
) {
    let body = json!({
        "machine": "m-1", "version": "v1", "workers": [],
        "tip_activity": progress_at.map(|progress_at| json!({
            "commit": commit, "handle": handle, "progress_at": progress_at,
        })),
    });
    assert_eq!(post(conn, "/machines/heartbeat", &body, now).0, 200);
}

fn offer(conn: &mut Connection, now: Timestamp) -> Value {
    let mut ask = free("m-1", &["local_j"]);
    ask["master_only"] = json!(true);
    let (status, reply) = post(conn, "/next", &ask, now);
    assert_eq!(status, 200, "{reply}");
    reply
}

fn diagnosed(lag: f64, initial_progress: f64) -> (Connection, String) {
    let mut conn = open();
    register(&mut conn);
    let (_, ids) = file_under(&mut conn, Parent::Loose, &[("Stuck landing", &[], &[])]);
    conn.execute(
        "UPDATE tickets SET status = 'closed', landed_at = ?1 WHERE id = ?2",
        [at(0.0).to_string(), ids[0].to_string()],
    )
    .unwrap();
    let ticket = master_lag(&mut conn, at(lag)).unwrap().remove(0).ticket;

    select(&mut conn, CANDIDATE, at(lag));
    beat(&mut conn, CANDIDATE, Some(at(initial_progress)), at(lag));
    diagnose(&mut conn, &ticket, lag + 1.0);
    (conn, ticket)
}

fn diagnose(conn: &mut Connection, ticket: &str, at_seconds: f64) {
    let reservation = offer(conn, at(at_seconds));
    assert_eq!(reservation["ticket"], ticket);
    let (status, reply) = post(
        conn,
        "/claims",
        &claim_reserved(&reservation, "local_j"),
        at(at_seconds + 1.0),
    );
    assert_eq!(status, 200, "{reply}");
    let mut release = release(ticket, "local_j");
    release["reason"] = json!("The selected candidate is making progress.");
    let (status, reply) = post(conn, "/release", &release, at(at_seconds + 2.0));
    assert_eq!(status, 200, "{reply}");
}

#[test]
fn the_same_progressing_candidate_defers_redispatch_for_at_most_twenty_minutes() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    let now = at(LAG + 20.0);
    beat(&mut conn, CANDIDATE, Some(now), now);
    assert_eq!(offer(&mut conn, now), Value::Null);
    assert_eq!(
        tickets::load(&conn, &ticket).unwrap().unwrap().status,
        Status::Open
    );
    assert!(
        view::available(&conn, now)
            .unwrap()
            .held
            .iter()
            .any(|held| held.id.as_str() == ticket && held.reason.contains("master-lag"))
    );

    let expiry = at(LAG + 3.0 + TIP_STALL_SECONDS as f64);
    beat(&mut conn, CANDIDATE, Some(expiry), expiry);
    assert_eq!(offer(&mut conn, expiry)["ticket"], ticket);
}

#[test]
fn a_new_required_failure_dispatches_the_alert_while_the_candidate_is_still_running() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    tips::note_check_failures(
        &mut conn,
        &TipCheckFailures {
            commit: CANDIDATE.parse().unwrap(),
            checks: vec![ResultKey {
                check: "tests:failed".parse().unwrap(),
                hash: "a".repeat(64).parse().unwrap(),
                platform: None,
            }],
        },
    )
    .unwrap();
    assert_eq!(offer(&mut conn, at(LAG + 4.0))["ticket"], ticket);
}

#[test]
fn a_known_candidate_failure_can_wait_while_its_regression_owner_makes_progress() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    let (_, repairs) = file_under(&mut conn, Parent::Loose, &[("Repair a check", &[], &[])]);
    let repair = repairs[0].as_str();
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('tests:failed', ?1, ?2, '0000001', 'open')",
        [repair, CANDIDATE],
    )
    .unwrap();
    assert_eq!(
        post(
            &mut conn,
            "/claims",
            &claim(repair, "local_r"),
            at(LAG + 4.0)
        )
        .0,
        200,
    );
    tips::note_check_failures(
        &mut conn,
        &TipCheckFailures {
            commit: CANDIDATE.parse().unwrap(),
            checks: vec![ResultKey {
                check: "tests:failed".parse().unwrap(),
                hash: "a".repeat(64).parse().unwrap(),
                platform: None,
            }],
        },
    )
    .unwrap();
    diagnose(&mut conn, &ticket, LAG + 5.0);
    assert_eq!(offer(&mut conn, at(LAG + 8.0)), Value::Null);

    assert_eq!(
        post(
            &mut conn,
            "/release",
            &release(repair, "local_r"),
            at(LAG + 9.0)
        )
        .0,
        200,
    );
    assert_eq!(offer(&mut conn, at(LAG + 10.0))["ticket"], ticket);
}

#[test]
fn replacement_of_the_candidate_dispatches_the_alert_even_if_the_new_round_progresses() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    let now = at(LAG + 4.0);
    select(&mut conn, "bbbb222", now);
    beat(&mut conn, "bbbb222", Some(now), now);
    assert_eq!(offer(&mut conn, now)["ticket"], ticket);
}

#[test]
fn stale_progress_dispatches_the_alert_even_with_a_fresh_heartbeat() {
    let progress = LAG - 60.0;
    let (mut conn, ticket) = diagnosed(LAG, progress);
    let now = at(progress + TIP_STALL_SECONDS as f64);
    beat(&mut conn, CANDIDATE, Some(at(progress)), now);
    assert_eq!(offer(&mut conn, now)["ticket"], ticket);
}

#[test]
fn a_heartbeat_that_drops_its_round_dispatches_the_alert_immediately() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    let now = at(LAG + 4.0);
    beat(&mut conn, CANDIDATE, None, now);
    assert_eq!(offer(&mut conn, now)["ticket"], ticket);
}

#[test]
fn restarting_verification_at_the_same_candidate_dispatches_the_alert() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    let now = at(LAG + 4.0);
    beat_round(&mut conn, CANDIDATE, "T-2", Some(now), now);
    assert_eq!(offer(&mut conn, now)["ticket"], ticket);
}

#[test]
fn six_hours_of_lag_dispatches_the_alert_even_during_live_verification() {
    let lag = FREEZE_SECONDS - 60.0;
    let (mut conn, ticket) = diagnosed(lag, lag);
    assert_eq!(offer(&mut conn, at(lag + 4.0)), Value::Null);
    assert_eq!(offer(&mut conn, at(FREEZE_SECONDS))["ticket"], ticket);
}
