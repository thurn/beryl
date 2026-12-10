//! Drive a diagnosed master-lag alert through release and the next dispatch offer.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::config::Rules;
use ignite_core::protocol::hub::{ResultKey, TipCheckFailures, TipFailure, TipState, TipVerified};
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{TIP_STALL_SECONDS, TipCandidate, TipCandidateUpdate};
use ignite_store::hub::{tickets, tips};

use super::super::queue::view;
use super::super::tests::{
    Parent, at, claim, claim_reserved, file_under, free, open, post, register, release,
};
use crate::upkeep::freeze::{self, FREEZE_SECONDS};
use crate::upkeep::justiciar::{DIAGNOSIS_KEY, MASTER_LAG_SECONDS, master_lag};

const LAG: f64 = MASTER_LAG_SECONDS + 60.0;
const CANDIDATE: &str = "aaaa111";

fn select(conn: &mut Connection, commit: &str, now: Timestamp) {
    let expected = tips::candidate(conn).unwrap();
    assert!(
        tips::update_candidate(
            conn,
            &TipCandidateUpdate {
                superseding: false,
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

fn alert(lag: f64) -> (Connection, String) {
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
    (conn, ticket)
}

fn diagnosed(lag: f64, initial_progress: f64) -> (Connection, String) {
    let (mut conn, ticket) = alert(lag);
    beat(&mut conn, CANDIDATE, Some(at(initial_progress)), at(lag));
    diagnose(&mut conn, &ticket, lag + 1.0);
    (conn, ticket)
}

fn diagnose(conn: &mut Connection, ticket: &str, at_seconds: f64) {
    claim_alert(conn, ticket, at_seconds);
    release_alert(conn, ticket, at_seconds + 2.0, None);
}

fn claim_alert(conn: &mut Connection, ticket: &str, at_seconds: f64) {
    let reservation = offer(conn, at(at_seconds));
    assert_eq!(reservation["ticket"], ticket);
    let (status, reply) = post(
        conn,
        "/claims",
        &claim_reserved(&reservation, "local_j"),
        at(at_seconds + 1.0),
    );
    assert_eq!(status, 200, "{reply}");
}

fn release_alert(conn: &mut Connection, ticket: &str, seconds: f64, saved_commits: Option<u32>) {
    let mut release = release(ticket, "local_j");
    release["reason"] = json!("The selected candidate is making progress.");
    if let Some(commits) = saved_commits {
        release["branch"] = json!(format!("refs/ignite/tickets/{ticket}"));
        release["saved_commits"] = json!(commits);
    }
    let (status, reply) = post(conn, "/release", &release, at(seconds));
    assert_eq!(status, 200, "{reply}");
}

fn result_key(check: &str) -> ResultKey {
    ResultKey {
        check: check.parse().unwrap(),
        hash: "a".repeat(64).parse().unwrap(),
        platform: None,
    }
}

fn finish_tip(conn: &Connection, seconds: f64, failure: Option<Vec<ResultKey>>) {
    tips::verified(
        conn,
        &TipVerified {
            commit: CANDIDATE.parse().unwrap(),
            machine: "m-1".parse().unwrap(),
            state: if failure.is_some() {
                TipState::Failed
            } else {
                TipState::Verified
            },
            regression_passes: None,
            regression_absences: None,
            failure: failure.map(|checks| TipFailure {
                checks,
                unverified_commits: vec![CANDIDATE.parse().unwrap()],
            }),
            failed_descendant: None,
        },
        at(seconds),
    )
    .unwrap();
}

fn claim_repair(conn: &mut Connection, seconds: f64) -> String {
    let (_, repairs) = file_under(conn, Parent::Loose, &[("Repair a check", &[], &[])]);
    let repair = repairs[0].as_str();
    conn.execute(
        "UPDATE tickets SET created_at = ?1 WHERE id = ?2",
        [at(seconds).to_string().as_str(), repair],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('tests:failed', ?1, ?2, '0000001', 'open')",
        [repair, CANDIDATE],
    )
    .unwrap();
    assert_eq!(
        post(conn, "/claims", &claim(repair, "local_r"), at(seconds)).0,
        200,
    );
    repair.to_owned()
}

fn completed_failure(lag: f64) -> (Connection, String, String) {
    let (mut conn, ticket) = alert(lag);
    beat(&mut conn, CANDIDATE, None, at(lag));
    claim_alert(&mut conn, &ticket, lag + 1.0);
    let repair = claim_repair(&mut conn, lag + 2.0);
    let checks = vec![result_key("tests:failed")];
    tips::note_check_failures(
        &mut conn,
        &TipCheckFailures {
            commit: CANDIDATE.parse().unwrap(),
            checks: checks.clone(),
        },
    )
    .unwrap();
    finish_tip(&conn, lag + 3.0, Some(checks));
    release_alert(&mut conn, &ticket, lag + 4.0, Some(0));
    (conn, ticket, repair)
}

#[test]
fn a_clean_fleet_release_refreshes_the_saved_ref_and_upkeep_closes_the_alert_after_catch_up() {
    let (mut conn, ticket) = alert(LAG);
    conn.execute(
        "UPDATE tickets SET metadata = json_set(metadata, '$.saved_branch', ?1) WHERE id = ?2",
        [format!("refs/ignite/tickets/{ticket}"), ticket.clone()],
    )
    .unwrap();
    beat(&mut conn, CANDIDATE, Some(at(LAG)), at(LAG));
    claim_alert(&mut conn, &ticket, LAG + 1.0);
    release_alert(&mut conn, &ticket, LAG + 3.0, Some(0));
    let row = tickets::load(&conn, &ticket).unwrap().unwrap();
    assert!(row.metadata.contains_key(DIAGNOSIS_KEY));
    assert_eq!(offer(&mut conn, at(LAG + 4.0)), Value::Null);

    finish_tip(&conn, LAG + 5.0, None);
    assert_eq!(offer(&mut conn, at(LAG + 6.0)), Value::Null);
    assert!(
        crate::upkeep::clearing::close_cleared(&mut conn, at(LAG + 7.0))
            .unwrap()
            .contains(&ticket)
    );
    assert_eq!(
        tickets::load(&conn, &ticket).unwrap().unwrap().status,
        Status::Closed
    );
}

#[test]
fn a_fleet_release_with_a_saved_commit_is_offered_even_without_file_paths() {
    let (mut conn, ticket) = alert(LAG);
    beat(&mut conn, CANDIDATE, Some(at(LAG)), at(LAG));
    claim_alert(&mut conn, &ticket, LAG + 1.0);
    release_alert(&mut conn, &ticket, LAG + 3.0, Some(1));
    assert_eq!(offer(&mut conn, at(LAG + 4.0))["ticket"], ticket);
}

#[test]
fn the_same_completed_failure_waits_for_its_repair_for_at_most_twenty_minutes() {
    let (mut conn, ticket, _) = completed_failure(LAG);
    assert_eq!(offer(&mut conn, at(LAG + 5.0)), Value::Null);
    let expiry = at(LAG + 4.0 + TIP_STALL_SECONDS as f64);
    beat(&mut conn, CANDIDATE, None, expiry);
    assert_eq!(offer(&mut conn, expiry)["ticket"], ticket);
}

#[test]
fn a_completed_failure_is_offered_when_its_repair_loses_its_owner() {
    let (mut conn, ticket, repair) = completed_failure(LAG);
    assert_eq!(offer(&mut conn, at(LAG + 5.0)), Value::Null);
    assert_eq!(
        post(
            &mut conn,
            "/release",
            &release(&repair, "local_r"),
            at(LAG + 6.0)
        )
        .0,
        200
    );
    assert_eq!(offer(&mut conn, at(LAG + 7.0))["ticket"], ticket);
}

#[test]
fn a_new_required_failure_in_the_completed_verdict_is_offered() {
    let (mut conn, ticket, _) = completed_failure(LAG);
    finish_tip(
        &conn,
        LAG + 6.0,
        Some(vec![result_key("tests:failed"), result_key("tests:new")]),
    );
    claim_alert(&mut conn, &ticket, LAG + 7.0);
    release_alert(&mut conn, &ticket, LAG + 9.0, Some(0));
    assert_eq!(offer(&mut conn, at(LAG + 10.0))["ticket"], ticket);
}

#[test]
fn six_hours_of_lag_dispatches_the_alert_even_with_a_progressing_repair() {
    let (mut conn, ticket, _) = completed_failure(FREEZE_SECONDS - 60.0);
    assert_eq!(offer(&mut conn, at(FREEZE_SECONDS - 50.0)), Value::Null);
    assert_eq!(offer(&mut conn, at(FREEZE_SECONDS))["ticket"], ticket);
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
            checks: vec![result_key("tests:failed")],
        },
    )
    .unwrap();
    assert_eq!(offer(&mut conn, at(LAG + 4.0))["ticket"], ticket);
}

#[test]
fn a_known_candidate_failure_can_wait_while_its_regression_owner_makes_progress() {
    let (mut conn, ticket) = diagnosed(LAG, LAG);
    let repair = claim_repair(&mut conn, LAG + 4.0);
    tips::note_check_failures(
        &mut conn,
        &TipCheckFailures {
            commit: CANDIDATE.parse().unwrap(),
            checks: vec![result_key("tests:failed")],
        },
    )
    .unwrap();
    diagnose(&mut conn, &ticket, LAG + 5.0);
    assert_eq!(offer(&mut conn, at(LAG + 8.0)), Value::Null);

    assert_eq!(
        post(
            &mut conn,
            "/release",
            &release(&repair, "local_r"),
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

#[test]
fn freeze_recovery_takes_over_an_already_offered_master_lag_alert() {
    let lag = FREEZE_SECONDS - 60.0;
    let (mut conn, ticket) = diagnosed(lag, lag);
    assert_eq!(offer(&mut conn, at(FREEZE_SECONDS))["ticket"], ticket);

    let now = at(FREEZE_SECONDS + 1.0);
    let report = freeze::pass(&mut conn, &Rules::default(), now).unwrap();
    assert!(report.frozen);
    assert_eq!(offer(&mut conn, now)["ticket"], report.filed[0].ticket);
    let still_frozen = at(FREEZE_SECONDS + TIP_STALL_SECONDS as f64 + 2.0);
    freeze::pass(&mut conn, &Rules::default(), still_frozen).unwrap();
    assert!(
        view::available(&conn, still_frozen)
            .unwrap()
            .held
            .iter()
            .any(|held| held.id.as_str() == ticket && held.reason.contains("master-lag"))
    );
    assert_eq!(
        tickets::load(&conn, &ticket).unwrap().unwrap().status,
        Status::Open
    );

    finish_tip(&conn, FREEZE_SECONDS + TIP_STALL_SECONDS as f64 + 3.0, None);
    let caught_up = at(FREEZE_SECONDS + TIP_STALL_SECONDS as f64 + 4.0);
    assert!(
        freeze::pass(&mut conn, &Rules::default(), caught_up)
            .unwrap()
            .lifted
    );
    assert!(
        crate::upkeep::clearing::close_cleared(&mut conn, caught_up)
            .unwrap()
            .contains(&ticket)
    );
}

#[test]
fn a_frozen_stall_still_dispatches_a_master_lag_alert_with_saved_work() {
    let (mut conn, ticket) = alert(LAG);
    claim_alert(&mut conn, &ticket, LAG + 1.0);
    release_alert(&mut conn, &ticket, LAG + 3.0, Some(1));

    let now = at(FREEZE_SECONDS);
    beat(&mut conn, CANDIDATE, None, now);
    let report = freeze::pass(&mut conn, &Rules::default(), now).unwrap();
    assert!(report.frozen);
    let recovery = report.filed[0].ticket.as_str();
    assert_eq!(
        post(&mut conn, "/claims", &claim(recovery, "local_r"), now).0,
        200
    );
    assert_eq!(offer(&mut conn, now)["ticket"], ticket);
}

/// A machine whose tip loop keeps starting rounds that end in a conflict reports a live round
/// with every heartbeat. The master-lag and freeze tickets name it and the conflict, so their
/// worker does not read the loop as healthy.
#[test]
fn lag_tickets_name_a_machine_whose_tip_rounds_end_without_a_verdict() {
    let conflict = "conflict: no landing tree became available for the check run";
    let mut conn = open();
    register(&mut conn);
    let (_, ids) = file_under(&mut conn, Parent::Loose, &[("Stuck landing", &[], &[])]);
    conn.execute(
        "UPDATE tickets SET status = 'closed', landed_at = ?1 WHERE id = ?2",
        [at(0.0).to_string(), ids[0].to_string()],
    )
    .unwrap();
    let ends: Vec<Value> = [("T-38", LAG - 60.0), ("T-37", LAG - 660.0)]
        .iter()
        .map(|(handle, seconds)| json!({"handle": handle, "at": at(*seconds), "line": conflict}))
        .collect();
    let body = json!({
        "machine": "m-1", "version": "v1", "workers": [],
        "tip_rounds_without_verdict": {"count": 2, "since": at(LAG - 660.0), "last": ends},
    });
    assert_eq!(
        post(&mut conn, "/machines/heartbeat", &body, at(LAG)).0,
        200
    );
    let expected = format!(
        "Tip rounds on jarvis ended without a verdict: 2 since {}, last: {conflict} (T-38 at {})",
        at(LAG - 660.0),
        at(LAG - 60.0),
    );

    let lag_ticket = master_lag(&mut conn, at(LAG)).unwrap().remove(0).ticket;
    let lag_body = tickets::load(&conn, &lag_ticket).unwrap().unwrap().body;
    assert!(lag_body.contains(&expected), "{lag_body}");

    assert_eq!(
        post(&mut conn, "/machines/heartbeat", &body, at(FREEZE_SECONDS)).0,
        200
    );
    let report = freeze::pass(&mut conn, &Rules::default(), at(FREEZE_SECONDS)).unwrap();
    let freeze_body = tickets::load(&conn, &report.filed[0].ticket)
        .unwrap()
        .unwrap()
        .body;
    assert!(freeze_body.contains(&expected), "{freeze_body}");
}
