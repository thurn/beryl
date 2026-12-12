use ignite_core::config::Os;
use ignite_core::fakes::FakeClock;
use ignite_core::ids::{CheckName, Commit, Handle, InputHash, MachineId};
use ignite_core::protocol::hub::MachineRegister;
use ignite_core::protocol::hub::{
    CheckState, Heartbeat, JusticiarCleared, JusticiarRecovery, JusticiarReport, ResultKey,
    TipCheckFailures,
};
use ignite_core::protocol::tickets::{Operation, Status, TicketType};
use ignite_core::time::Timestamp;
use ignite_core::tipround::{TIP_STALL_SECONDS, TipActivity, TipCandidate, TipCandidateUpdate};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, check_state, fleet, tips};
use rusqlite::{Connection, params};

use super::clearing::{HOLD_SECONDS, RETURNED_HOLD_SECONDS, close_cleared};
use super::filing::{Author, Change, UPKEEP};
use super::justiciar::{self, MASTER_LAG_SECONDS};
use super::regression_stalls::{FALLBACK_AGE_SECONDS, INACTIVE_SECONDS};
use super::tests::{apply, comment_count, create, start, ticket};

fn report(subject: &str, evidence: String) -> JusticiarReport {
    JusticiarReport {
        subject: subject.to_owned(),
        title: "Emergency".to_owned(),
        details: String::new(),
        evidence,
        machine: "m-1".parse().unwrap(),
        host: "one".to_owned(),
        on_machine: true,
        person: false,
    }
}

#[test]
fn the_reporting_machine_clears_a_loop_and_a_new_failure_reopens_its_ticket() {
    let clock = FakeClock::new(Timestamp::EPOCH);
    let mut conn = hub::open_in_memory().unwrap();
    let mut fault = report("loop:mirror", "old-daemon-evidence".to_owned());
    let filed = justiciar::report(&mut conn, UPKEEP, &fault, clock.now()).unwrap();
    clock.advance(1.0);
    let mut cleared = JusticiarCleared {
        subject: fault.subject.clone(),
        recovery: JusticiarRecovery::LoopRound {
            finished_at: clock.now(),
        },
    };
    justiciar::cleared(&mut conn, &"m-2".parse().unwrap(), &cleared, clock.now()).unwrap();
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(HOLD_SECONDS);
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());

    justiciar::cleared(&mut conn, &fault.machine, &cleared, clock.now()).unwrap();
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(HOLD_SECONDS - 1.0);
    justiciar::cleared(&mut conn, &fault.machine, &cleared, clock.now()).unwrap();
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(1.0);
    assert_eq!(
        close_cleared(&mut conn, clock.now()).unwrap(),
        std::slice::from_ref(&filed.ticket)
    );

    fault.evidence = format!("{}|next-daemon-run", clock.now());
    let returned = justiciar::report(&mut conn, UPKEEP, &fault, clock.now()).unwrap();
    assert_eq!(returned.change, Change::Reopened);
    assert_eq!(returned.ticket, filed.ticket);
    justiciar::cleared(&mut conn, &fault.machine, &cleared, clock.now()).unwrap();
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(RETURNED_HOLD_SECONDS);
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());

    cleared.recovery = JusticiarRecovery::LoopRound {
        finished_at: clock.now(),
    };
    justiciar::cleared(&mut conn, &fault.machine, &cleared, clock.now()).unwrap();
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(HOLD_SECONDS);
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(RETURNED_HOLD_SECONDS - HOLD_SECONDS);
    assert_eq!(
        close_cleared(&mut conn, clock.now()).unwrap(),
        [filed.ticket]
    );
}

#[test]
fn a_new_loop_ticket_waits_for_the_settle_window_and_closes_at_once_on_recovery() {
    let clock = FakeClock::new(Timestamp::EPOCH);
    let mut conn = hub::open_in_memory().unwrap();
    let fault = report("loop:ignite-delegates", format!("{}|run-1", clock.now()));
    let filed = justiciar::report(&mut conn, UPKEEP, &fault, clock.now()).unwrap();
    let created = ticket(&conn, &filed.ticket);
    assert_eq!(
        created.defer_until,
        Some(clock.now().plus_seconds(justiciar::LOOP_SETTLE_SECONDS))
    );

    clock.advance(15.0);
    let cleared = JusticiarCleared {
        subject: fault.subject.clone(),
        recovery: JusticiarRecovery::LoopRound {
            finished_at: clock.now(),
        },
    };
    justiciar::cleared(&mut conn, &fault.machine, &cleared, clock.now()).unwrap();
    assert_eq!(
        close_cleared(&mut conn, clock.now()).unwrap(),
        [filed.ticket]
    );
}

#[test]
fn recovery_does_not_close_a_persons_ticket_or_erase_a_later_sighting() {
    let clock = FakeClock::new(Timestamp::EPOCH);
    let mut conn = hub::open_in_memory().unwrap();
    let mut fault = report("crash:startup:", "first.json".to_owned());
    let crash = justiciar::report(&mut conn, UPKEEP, &fault, clock.now())
        .unwrap()
        .ticket;
    let request = report("request:worker", "request".to_owned());
    let manual = justiciar::report(&mut conn, UPKEEP, &request, clock.now())
        .unwrap()
        .ticket;
    let idle = report("idle:audit", "audit@date".to_owned());
    let touched = justiciar::report(&mut conn, UPKEEP, &idle, clock.now())
        .unwrap()
        .ticket;
    apply(
        &mut conn,
        vec![Operation::Comment {
            id: touched.clone(),
            text: "Investigating".to_owned(),
        }],
        clock.now(),
    );

    let clear = |conn: &mut _, report: &JusticiarReport| {
        let message = JusticiarCleared {
            subject: report.subject.clone(),
            recovery: JusticiarRecovery::Sighting {
                evidence: report.evidence.clone(),
            },
        };
        justiciar::cleared(conn, &report.machine, &message, clock.now()).unwrap();
    };
    clear(&mut conn, &fault);
    clear(&mut conn, &request);
    clear(&mut conn, &idle);
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    let old = fault.clone();
    fault.evidence = "another-crash.json".to_owned();
    justiciar::report(&mut conn, UPKEEP, &fault, clock.now()).unwrap();
    clear(&mut conn, &old);

    clock.advance(2.0 * HOLD_SECONDS);
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    assert_eq!(ticket(&conn, &crash).status, Status::Open);
    assert_eq!(ticket(&conn, &manual).status, Status::Open);
    assert_eq!(ticket(&conn, &touched).status, Status::Open);
    assert_eq!(comment_count(&conn, &touched), 1);

    clear(&mut conn, &fault);
    assert!(close_cleared(&mut conn, clock.now()).unwrap().is_empty());
    clock.advance(HOLD_SECONDS);
    assert_eq!(close_cleared(&mut conn, clock.now()).unwrap(), [crash]);
    assert_eq!(ticket(&conn, &manual).status, Status::Open);
    assert_eq!(ticket(&conn, &touched).status, Status::Open);
}

#[test]
fn a_failed_tip_after_a_regression_fix_ends_the_verification_wait() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let landed = apply(
        &mut conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        [clock.now().to_string(), landed[0].clone()],
    )
    .unwrap();
    clock.advance(MASTER_LAG_SECONDS + 60.0);

    // An earlier tip failed before the regression fix landed.
    let earlier_fail = clock.now().to_string();
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, verified, state) VALUES ('aaaa111', ?1, ?1, 'failed')",
        [&earlier_fail],
    )
    .unwrap();
    clock.advance(60.0);

    let reg = apply(
        &mut conn,
        vec![create("pytest fails", TicketType::Bug, None, &[])],
        clock.now(),
    );
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('quality:unit', ?1, 'aaaa111', '0000000', 'open')",
        [&reg[0]],
    )
    .unwrap();
    let fix_at = clock.now().to_string();
    conn.execute(
        "UPDATE tickets SET landed_at = ?1, status = 'closed', closed_at = ?1 WHERE id = ?2",
        [&fix_at, &reg[0]],
    )
    .unwrap();

    // Still awaiting verification: the earlier failure predates the fix.
    clock.advance(60.0);
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // A tip seen after the fix landed fails, so the fix did not end the stall.
    let later_fail = clock.now().to_string();
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, verified, state) VALUES ('bbbb222', ?1, ?1, 'failed')",
        [&later_fail],
    )
    .unwrap();
    clock.advance(60.0);
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Created);
    assert!(
        ticket(&conn, &filed[0].ticket)
            .title
            .starts_with("master has not moved")
    );
}

fn setup_old_regression_stall(
    conn: &mut Connection,
    clock: &FakeClock,
) -> (String, String, String) {
    let regression = apply(
        conn,
        vec![create("pytest fails", TicketType::Bug, None, &[])],
        clock.now(),
    )[0]
    .clone();
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('quality:unit', ?1, 'bbbbbbb', 'aaaaaaa', 'open')",
        [&regression],
    )
    .unwrap();
    // The regression is old enough to count as stalled while the stuck landing has waited only
    // `MASTER_LAG_SECONDS`, well short of the bound after which regressions no longer stand in
    // for a master-lag ticket.
    clock.advance(FALLBACK_AGE_SECONDS - MASTER_LAG_SECONDS);
    let landed = apply(
        conn,
        vec![create("landed work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET landed_at = ?2 WHERE id = ?1",
        params![landed[0], clock.now().to_string()],
    )
    .unwrap();
    clock.advance(MASTER_LAG_SECONDS);
    apply(
        conn,
        vec![Operation::Claim {
            id: regression.clone(),
        }],
        clock.now(),
    );
    let holder: String = conn
        .query_row(
            "SELECT assignee FROM tickets WHERE id = ?1",
            [&regression],
            |row| row.get(0),
        )
        .unwrap();
    let filed = justiciar::master_lag(conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Created);
    let escalation = filed[0].ticket.clone();
    assert!(
        ticket(conn, &escalation)
            .body
            .contains("historical 90th-percentile")
    );
    (regression, holder, escalation)
}

#[test]
fn a_closed_regression_stall_waits_for_the_same_reason_and_escalates_on_a_new_one() {
    let clock = FakeClock::new(Timestamp::parse("2026-06-01T00:00:00Z").unwrap());
    let mut conn = hub::open_in_memory().unwrap();
    let (_regression, _holder, escalation) = setup_old_regression_stall(&mut conn, &clock);

    apply(
        &mut conn,
        vec![Operation::Close {
            id: escalation.clone(),
            reason: "Holder is actively working".to_owned(),
            include_ready: false,
        }],
        clock.now(),
    );

    // Same Stall::Old reason is suppressed immediately after the worker closes the escalation.
    clock.advance(10.0);
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // A different stall reason (Inactive) escalates right away without waiting for the grace
    // window, by reopening the escalation the worker closed.
    clock.advance(INACTIVE_SECONDS);
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Reopened);
    assert_eq!(filed[0].ticket, escalation);
    let comments = hub::tickets::comments(&conn, &escalation).unwrap();
    assert!(
        comments
            .last()
            .unwrap()
            .text
            .contains("last recorded activity")
    );
}

#[test]
fn a_closed_regression_stall_is_not_refiled_for_the_same_reason() {
    let clock = FakeClock::new(Timestamp::parse("2026-06-01T00:00:00Z").unwrap());
    let mut conn = hub::open_in_memory().unwrap();
    let (regression, holder, escalation) = setup_old_regression_stall(&mut conn, &clock);

    apply(
        &mut conn,
        vec![Operation::Close {
            id: escalation.clone(),
            reason: "Holder is actively working".to_owned(),
            include_ready: false,
        }],
        clock.now(),
    );

    // Keep the holder active past the grace window so the stall remains Stall::Old.
    clock.advance(MASTER_LAG_SECONDS - 10.0);
    conn.execute(
        "INSERT INTO records (ticket, session, at, verb, machine, class, queued_s, wall_s, cpu_s,
                              peak_mb, outcome, ignite)
         VALUES (?1, ?2, ?3, 'test', 'machine', 'agent', 0, 0, 0, 0, 'pass', 'test')",
        params![regression, holder, clock.now().to_string()],
    )
    .unwrap();
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // After the grace window the escalation the worker closed already holds this stall
    // reason, so the same report changes nothing instead of filing the same escalation again.
    // Total lag has now reached four hours, after which open regressions no longer stand in
    // for a master-lag ticket, so one is filed.
    clock.advance(10.0);
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 2);
    assert_eq!(filed[0].change, Change::Unchanged);
    assert_eq!(filed[0].ticket, escalation);
    assert_eq!(ticket(&conn, &escalation).status, Status::Closed);
    assert_eq!(filed[1].change, Change::Created);
    assert_ne!(filed[1].ticket, escalation);
}

#[test]
fn a_failed_tip_after_a_closed_master_lag_ticket_ends_its_grace_window() {
    let clock = FakeClock::new(Timestamp::parse("2026-06-01T00:00:00Z").unwrap());
    let mut conn = hub::open_in_memory().unwrap();
    let landing = apply(
        &mut conn,
        vec![create("Stuck landing", TicketType::Task, None, &[])],
        clock.now(),
    )[0]
    .clone();
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), landing],
    )
    .unwrap();

    clock.advance(MASTER_LAG_SECONDS + 60.0);
    let first = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(first.len(), 1);

    // Worker lands a fix and closes the master-lag ticket.
    let landed_at = clock.now().to_string();
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![landed_at, first[0].ticket],
    )
    .unwrap();
    clock.advance(2.0);
    apply(
        &mut conn,
        vec![Operation::Close {
            id: first[0].ticket.clone(),
            reason: "Landed fix".to_owned(),
            include_ready: false,
        }],
        clock.now(),
    );

    // While no tip seen at or after the fix has failed, the grace window holds.
    clock.advance(60.0);
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // Once a tip seen after the fix fails, master_lag reopens the ticket right away.
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, state) VALUES ('deadbeef', ?1, 'failed')",
        params![clock.now().to_string()],
    )
    .unwrap();
    let second = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].change, Change::Reopened);
    assert_eq!(second[0].ticket, first[0].ticket);
}

#[test]
fn a_regression_closed_without_a_landing_waits_for_verification() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let landed = apply(
        &mut conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), landed[0]],
    )
    .unwrap();
    clock.advance(MASTER_LAG_SECONDS + 60.0);

    let reg = apply(
        &mut conn,
        vec![create("pytest fails", TicketType::Bug, None, &[])],
        clock.now(),
    );
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('pytest:manifest', ?1, 'aaaa111', '0000000', 'open')",
        [&reg[0]],
    )
    .unwrap();
    // Closed as already fixed on staging, with no landed_at on the regression ticket.
    conn.execute(
        "UPDATE tickets SET status = 'closed', closed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), reg[0]],
    )
    .unwrap();

    clock.advance(30.0 * 60.0);
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // A later failed tip ends the wait immediately.
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, verified, state) VALUES ('bbbb222', ?1, ?1, 'failed')",
        [clock.now().to_string()],
    )
    .unwrap();
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Created);
}

#[test]
fn switching_off_a_regression_check_waits_for_verification() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let landed = apply(
        &mut conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), landed[0]],
    )
    .unwrap();
    clock.advance(MASTER_LAG_SECONDS + 60.0);

    let reg = apply(
        &mut conn,
        vec![create("interface fails", TicketType::Bug, None, &[])],
        clock.now(),
    );
    conn.execute(
        "INSERT INTO checks (name, family, kind, state, check_group)
         VALUES ('client-interface:walkers', 'client-interface', 'regression', 'on', 'g')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('client-interface:walkers', ?1, 'aaaa111', '0000000', 'open')",
        [&reg[0]],
    )
    .unwrap();
    check_state::switch(
        &conn,
        &check_state::Switch {
            check: "client-interface:walkers",
            state: CheckState::Off,
            actor: UPKEEP.actor,
            machine: UPKEEP.machine,
            note: "unproven check switched off",
            ticket: Some(&reg[0]),
            at: clock.now(),
        },
    )
    .unwrap();

    // Seconds after switching the check off, tip verification has not finished its next round.
    clock.advance(30.0);
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // Once the verification wait expires without master moving, master_lag files.
    clock.advance(MASTER_LAG_SECONDS);
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Created);
}

#[test]
fn a_progressing_tip_round_delays_master_lag_until_stall_or_cap() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let landed = apply(
        &mut conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    );
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), landed[0]],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO machines (id, name, os, cores, memory_mb, last_seen, version)
         VALUES ('m-1', 'one', 'macos', 8, 16384, ?1, 'v1')",
        [clock.now().to_string()],
    )
    .unwrap();

    clock.advance(MASTER_LAG_SECONDS + 60.0);
    let commit = Commit::new("cccc000").unwrap();
    assert!(
        tips::update_candidate(
            &mut conn,
            &TipCandidateUpdate {
                superseding: false,
                expected: None,
                replacement: TipCandidate {
                    commit: commit.clone(),
                    retry_on_new_tip: false,
                    fallback: None,
                },
            },
            clock.now(),
        )
        .unwrap()
    );
    let beat = |conn: &mut Connection, progress_at: Timestamp, now: Timestamp| {
        fleet::heartbeat(
            conn,
            &Heartbeat {
                booted_at: None,
                machine: MachineId::new("m-1").unwrap(),
                version: "v1".to_owned(),
                workers: Vec::new(),
                cli_apps: Vec::new(),
                families: None,
                capacity: None,
                sample: None,
                tree_volumes: None,
                tip_activity: Some(TipActivity {
                    commit: commit.clone(),
                    handle: Handle::new("T-1").unwrap(),
                    progress_at,
                }),
                tip_rounds_without_verdict: None,
            },
            now,
        )
        .unwrap();
    };

    // Clean progressing round delays master_lag.
    beat(&mut conn, clock.now(), clock.now());
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // Fresh candidate with an observed check failure still waits for the round to finish.
    tips::note_check_failures(
        &mut conn,
        &TipCheckFailures {
            commit: commit.clone(),
            checks: vec![ResultKey {
                check: CheckName::new("clippy:session").unwrap(),
                hash: InputHash::new("a".repeat(64)).unwrap(),
                platform: None,
            }],
        },
    )
    .unwrap();
    clock.advance(60.0);
    beat(&mut conn, clock.now(), clock.now());
    assert!(
        justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // If the round stalls without progress, master_lag fires immediately.
    let stalled_at = clock.now();
    clock.advance(TIP_STALL_SECONDS as f64);
    beat(&mut conn, stalled_at, clock.now());
    let filed = justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Created);
}

/// A CLI hold reported during a machine's network outage ends when the network returns. The
/// daemon sends the end before it offers the held app's slots, so the ticket closes at once,
/// before one of those slots can claim it and find nothing to do. A worker who already claimed
/// it is told instead.
#[test]
fn a_cli_holds_end_closes_its_unclaimed_ticket_at_once() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let hold = report("cli-hold:claude", "2026-11-17T09:02:50.487Z".to_owned());
    let open = justiciar::report(&mut conn, UPKEEP, &hold, clock.now())
        .unwrap()
        .ticket;
    let claimed_hold = report("cli-hold:codex", "2026-11-17T09:03:00.000Z".to_owned());
    let claimed = justiciar::report(&mut conn, UPKEEP, &claimed_hold, clock.now())
        .unwrap()
        .ticket;
    apply(
        &mut conn,
        vec![Operation::Claim {
            id: claimed.clone(),
        }],
        clock.now(),
    );
    clock.advance(6.0 * 3600.0);

    let end = |hold: &JusticiarReport, evidence: &str| JusticiarCleared {
        subject: hold.subject.clone(),
        recovery: JusticiarRecovery::Sighting {
            evidence: evidence.to_owned(),
        },
    };
    // The end of an earlier hold changes nothing.
    let stale = end(&hold, "2026-11-16T00:00:00.000Z");
    justiciar::cleared(&mut conn, &hold.machine, &stale, clock.now()).unwrap();
    assert_eq!(ticket(&conn, &open).status, Status::Open);

    justiciar::cleared(
        &mut conn,
        &hold.machine,
        &end(&hold, &hold.evidence),
        clock.now(),
    )
    .unwrap();
    let closed = ticket(&conn, &open);
    assert_eq!(closed.status, Status::Closed);
    assert!(
        closed
            .close_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("probe turn")),
        "{closed:?}"
    );

    let ended = end(&claimed_hold, &claimed_hold.evidence);
    justiciar::cleared(&mut conn, &claimed_hold.machine, &ended, clock.now()).unwrap();
    assert_eq!(ticket(&conn, &claimed).status, Status::InProgress);
    assert_eq!(comment_count(&conn, &claimed), 1);
}

/// A machine's expired CLI login is work for a person: its ticket asks for one, is pinned to no
/// machine (the reporting machine's only app is the held one) and carries neither the
/// `justiciar` nor the `hub` label, which would offer it to workers. The probe that passes once
/// someone signs the CLI in still closes it.
#[test]
fn an_expired_login_files_a_person_ticket_that_a_passing_probe_closes() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let register = MachineRegister {
        machine: MachineId::new("m-1").unwrap(),
        name: "one".to_owned(),
        os: Os::Macos,
        cores: 16,
        memory_mb: 65_536,
        families: Vec::new(),
        version: "v".to_owned(),
    };
    fleet::register(&conn, &register, clock.now()).unwrap();
    let author = Author {
        actor: "daemon",
        machine: "m-1",
    };
    let mut hold = report("cli-hold:claude", "2026-12-11T21:40:00.000Z".to_owned());
    hold.person = true;
    let id = justiciar::report(&mut conn, author, &hold, clock.now())
        .unwrap()
        .ticket;
    let filed = ticket(&conn, &id);
    assert_eq!(filed.status, Status::Open);
    assert_eq!(filed.labels, ["needs:person"], "{filed:?}");
    assert!(
        !filed.body.contains("ignite guide justiciar"),
        "{}",
        filed.body
    );

    // A second sighting of the same hold adds to the same ticket.
    clock.advance(600.0);
    let again = justiciar::report(&mut conn, author, &hold, clock.now()).unwrap();
    assert_eq!(again.ticket, id);

    clock.advance(3_600.0);
    let end = JusticiarCleared {
        subject: hold.subject.clone(),
        recovery: JusticiarRecovery::Sighting {
            evidence: hold.evidence.clone(),
        },
    };
    justiciar::cleared(&mut conn, &hold.machine, &end, clock.now()).unwrap();
    let closed = ticket(&conn, &id);
    assert_eq!(closed.status, Status::Closed);
    assert!(
        closed
            .close_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("probe turn")),
        "{closed:?}"
    );
}

#[test]
fn a_reopened_cli_hold_auto_closes_when_cleared_before_anyone_touches_it() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut hold = report("cli-hold:agy-gemini", "2026-12-07T03:20:00.000Z".to_owned());
    let id = justiciar::report(&mut conn, UPKEEP, &hold, clock.now())
        .unwrap()
        .ticket;

    // A worker claims, comments on, and closes the first occurrence.
    apply(
        &mut conn,
        vec![
            Operation::Claim { id: id.clone() },
            Operation::Comment {
                id: id.clone(),
                text: "Investigated first hold".to_owned(),
            },
            Operation::Close {
                id: id.clone(),
                reason: "Recovered".to_owned(),
                include_ready: false,
            },
        ],
        clock.now(),
    );
    assert_eq!(ticket(&conn, &id).status, Status::Closed);

    // A new sighting reopens the ticket, then clears before anyone touches the reopened occurrence.
    clock.advance(1_800.0);
    hold.evidence = "2026-12-07T03:54:03.134Z".to_owned();
    let reopened = justiciar::report(&mut conn, UPKEEP, &hold, clock.now()).unwrap();
    assert_eq!(reopened.change, Change::Reopened);
    assert_eq!(reopened.ticket, id);
    assert_eq!(ticket(&conn, &id).status, Status::Open);

    clock.advance(300.0);
    let cleared = JusticiarCleared {
        subject: hold.subject.clone(),
        recovery: JusticiarRecovery::Sighting {
            evidence: hold.evidence.clone(),
        },
    };
    justiciar::cleared(&mut conn, &hold.machine, &cleared, clock.now()).unwrap();
    let closed = ticket(&conn, &id);
    assert_eq!(closed.status, Status::Closed);
    assert!(
        closed
            .close_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("probe turn")),
        "{closed:?}"
    );
}

#[test]
fn a_reopened_automatic_ticket_touched_after_reopen_does_not_auto_close() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut commented_hold = report("cli-hold:agy-gemini", "2026-12-07T03:20:00.000Z".to_owned());
    let commented_id = justiciar::report(&mut conn, UPKEEP, &commented_hold, clock.now())
        .unwrap()
        .ticket;
    let mut edited_hold = report("cli-hold:codex", "2026-12-07T03:21:00.000Z".to_owned());
    let edited_id = justiciar::report(&mut conn, UPKEEP, &edited_hold, clock.now())
        .unwrap()
        .ticket;

    for id in [&commented_id, &edited_id] {
        apply(
            &mut conn,
            vec![
                Operation::Claim { id: id.clone() },
                Operation::Close {
                    id: id.clone(),
                    reason: "Recovered".to_owned(),
                    include_ready: false,
                },
            ],
            clock.now(),
        );
    }

    clock.advance(1_800.0);
    commented_hold.evidence = "2026-12-07T03:54:03.134Z".to_owned();
    edited_hold.evidence = "2026-12-07T03:55:00.000Z".to_owned();
    assert_eq!(
        justiciar::report(&mut conn, UPKEEP, &commented_hold, clock.now())
            .unwrap()
            .change,
        Change::Reopened
    );
    assert_eq!(
        justiciar::report(&mut conn, UPKEEP, &edited_hold, clock.now())
            .unwrap()
            .change,
        Change::Reopened
    );

    clock.advance(60.0);
    apply(
        &mut conn,
        vec![
            Operation::Comment {
                id: commented_id.clone(),
                text: "Looking into the new hold".to_owned(),
            },
            Operation::Update {
                id: edited_id.clone(),
                set: None,
                add_labels: vec!["investigating".to_owned()],
                remove_labels: Vec::new(),
                set_meta: std::collections::BTreeMap::new(),
                unset_meta: Vec::new(),
            },
        ],
        clock.now(),
    );

    clock.advance(60.0);
    for hold in [&commented_hold, &edited_hold] {
        let cleared = JusticiarCleared {
            subject: hold.subject.clone(),
            recovery: JusticiarRecovery::Sighting {
                evidence: hold.evidence.clone(),
            },
        };
        justiciar::cleared(&mut conn, &hold.machine, &cleared, clock.now()).unwrap();
    }
    assert_eq!(ticket(&conn, &commented_id).status, Status::Open);
    assert_eq!(ticket(&conn, &edited_id).status, Status::Open);
}
