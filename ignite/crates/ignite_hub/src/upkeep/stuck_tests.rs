//! What `stuck::stuck_epics` finds beyond a plain blocked epic: tickets no machine can take,
//! loops under no epic, and claims held too long, which are given back or left to the
//! dashboard rather than reported.

use std::collections::BTreeMap;

use ignite_core::config::Os;
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::hub::{Heartbeat, MachineRegister, WorkerRole, WorkerState};
use ignite_core::protocol::tickets::{EdgeKind, Operation, Status, TicketType};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, edges};

use super::Upkeep;
use super::stuck::{STOPPED_SECONDS, active_held, release_held};
use super::tests::{all_tickets, apply, comment_count, create, start, ticket};

fn label(id: &str, label: &str) -> Operation {
    Operation::Update {
        id: id.to_owned(),
        set: None,
        add_labels: vec![label.to_owned()],
        remove_labels: Vec::new(),
        set_meta: BTreeMap::new(),
        unset_meta: Vec::new(),
    }
}

#[test]
fn an_epic_waiting_only_on_a_person_or_an_absent_machine_is_stuck() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let epic = apply(
        &mut conn,
        vec![create("Epic", TicketType::Epic, None, &[])],
        clock.now(),
    );
    let inside = apply(
        &mut conn,
        vec![create("Sign", TicketType::Task, Some(&epic[0]), &[])],
        clock.now(),
    );
    // Ready and with no needs: label, so a worker can take it.
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );
    apply(
        &mut conn,
        vec![label(&inside[0], "needs:person")],
        clock.now(),
    );
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.tickets_filed.len(), 1);
    let filed = ticket(&conn, &report.tickets_filed[0]);
    assert!(filed.title.contains(&epic[0]));
    assert!(filed.body.contains("needs:person"), "{}", filed.body);
    assert!(filed.labels.contains(&"graph-repair".to_owned()));
    assert!(filed.labels.contains(&"hub".to_owned()));
    assert!(filed.labels.contains(&"needs:fleet".to_owned()));

    // An open repair filed by an older hub already holds this sighting.
    let id = filed.id.as_str();
    apply(
        &mut conn,
        vec![Operation::Update {
            id: id.to_owned(),
            set: None,
            add_labels: vec!["tier:light".to_owned()],
            remove_labels: vec!["needs:fleet".to_owned()],
            set_meta: BTreeMap::new(),
            unset_meta: Vec::new(),
        }],
        clock.now(),
    );
    let comments = comment_count(&conn, id);
    clock.advance(600.0);
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.tickets_filed, [id]);
    let refreshed = ticket(&conn, id);
    assert_eq!(refreshed.status, Status::Open);
    for label in ["graph-repair", "hub", "tier:light", "needs:fleet"] {
        assert!(refreshed.labels.iter().any(|item| item == label));
    }
    assert_eq!(comment_count(&conn, id), comments);
    clock.advance(600.0);
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );
}

/// A manifest change can leave a ready ticket filed earlier with no machine that could take it:
/// here its named path becomes an input of a Linux-only family while the fleet has only a Mac.
/// Its epic is reported with the reason, as for an unknown pin.
#[test]
fn an_epic_whose_only_ready_ticket_no_machine_could_take_is_stuck() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    conn.execute(
        "INSERT INTO machines (id, name, os, cores, memory_mb, families, version, last_seen)
         VALUES ('m-1', 'mac', 'macos', 8, 1, '[]', 'v', '2026-11-17T12:00:00Z')",
        [],
    )
    .unwrap();
    let epic = apply(
        &mut conn,
        vec![create("Epic", TicketType::Epic, None, &[])],
        clock.now(),
    );
    let mut inside = create("Pack it", TicketType::Task, Some(&epic[0]), &[]);
    if let Operation::Create { fields, .. } = &mut inside {
        fields.body = Some("Change `tools/pack/windows.py`.".to_owned());
    }
    let inside = apply(&mut conn, vec![inside], clock.now());
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );

    let manifest = ignite_core::manifest::Manifest::from_files(&[(
        std::path::PathBuf::from("pack.toml"),
        r#"
[family.windows-package]
kind = "regression"
adapter = "jsonl"
platforms = ["linux"]
list = "list"
run = "run"
inputs = ["tools/pack/**"]
"#
        .to_owned(),
    )])
    .unwrap();
    crate::routes::dispatch::publish_check_families(&conn, &manifest).unwrap();
    clock.advance(600.0);
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.tickets_filed.len(), 1, "{report:?}");
    let filed = ticket(&conn, &report.tickets_filed[0]);
    assert!(filed.title.contains(&epic[0]));
    assert!(filed.body.contains(&inside[0]), "{}", filed.body);
    assert!(
        filed
            .body
            .contains("`windows-package` (linux only, from `tools/pack/windows.py`)"),
        "{}",
        filed.body
    );
}

#[test]
fn an_epic_whose_children_await_approval_is_not_stuck() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let epic = apply(
        &mut conn,
        vec![create("Epic", TicketType::Epic, None, &[])],
        clock.now(),
    );
    let mut child = create("Child", TicketType::Task, Some(&epic[0]), &[]);
    if let Operation::Create { fields, .. } = &mut child {
        fields.status = Some(Status::PendingApproval);
    }
    apply(&mut conn, vec![child], clock.now());
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );
}

#[test]
fn a_loop_of_tickets_under_no_epic_is_reported_once() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let ids = apply(
        &mut conn,
        vec![
            create("A", TicketType::Task, None, &[]),
            create("B", TicketType::Task, None, &[]),
            create("C", TicketType::Task, None, &[]),
        ],
        clock.now(),
    );
    // The batch refuses a loop, so write the edges as old data or an import would have.
    edges::add(&conn, &ids[0], &ids[1], EdgeKind::Blocks).unwrap();
    edges::add(&conn, &ids[1], &ids[0], EdgeKind::Blocks).unwrap();
    edges::add(&conn, &ids[2], &ids[0], EdgeKind::Blocks).unwrap();
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.tickets_filed.len(), 1);
    let filed = ticket(&conn, &report.tickets_filed[0]);
    assert!(filed.labels.contains(&"graph-repair".to_owned()));
    assert!(filed.labels.contains(&"needs:fleet".to_owned()));
    assert!(filed.title.contains(&ids[0]) && filed.title.contains(&ids[1]));
    // C waits on the loop but is not in it.
    assert!(!filed.title.contains(&ids[2]));
    clock.advance(600.0);
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );
    assert_eq!(
        all_tickets(&conn, clock.now())
            .iter()
            .filter(|t| t.labels.contains(&"graph-repair".to_owned()))
            .count(),
        1
    );
}

#[test]
fn an_epic_waiting_on_a_moving_epic_is_not_stuck() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let milestone = apply(
        &mut conn,
        vec![create("Milestone", TicketType::Epic, None, &[])],
        clock.now(),
    );
    let phase = apply(
        &mut conn,
        vec![create("Phase", TicketType::Epic, None, &[])],
        clock.now(),
    );
    let last = apply(
        &mut conn,
        vec![create("Last phase", TicketType::Epic, None, &[])],
        clock.now(),
    );
    // Restore the external dependencies as they would appear in an older database.
    edges::add(&conn, &phase[0], &milestone[0], EdgeKind::Blocks).unwrap();
    edges::add(&conn, &last[0], &phase[0], EdgeKind::Blocks).unwrap();
    let work = apply(
        &mut conn,
        vec![
            create("Work", TicketType::Task, Some(&milestone[0]), &[]),
            create("Later", TicketType::Task, Some(&phase[0]), &[]),
            create("Last", TicketType::Task, Some(&last[0]), &[]),
        ],
        clock.now(),
    );
    // Later waits on the milestone epic, whose own ticket is ready, so the phase moves; Last
    // waits on the phase, so the last phase moves too.
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );
    // Once nothing under the milestone can move, all three epics are stuck.
    apply(
        &mut conn,
        vec![label(&work[0], "needs:person")],
        clock.now(),
    );
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    let titles: Vec<String> = report
        .tickets_filed
        .iter()
        .map(|id| ticket(&conn, id).title)
        .collect();
    assert!(titles.iter().any(|t| t.contains(&phase[0])), "{titles:?}");
    assert!(
        titles.iter().any(|t| t.contains(&milestone[0])),
        "{titles:?}"
    );
    assert!(titles.iter().any(|t| t.contains(&last[0])), "{titles:?}");
}

/// An epic whose first ticket is deferred, with a second ticket waiting on it.
fn deferred_first_ticket(conn: &mut rusqlite::Connection, now: Timestamp) -> (String, String) {
    let epic = apply(conn, vec![create("Epic", TicketType::Epic, None, &[])], now);
    let first = apply(
        conn,
        vec![create("First", TicketType::Task, Some(&epic[0]), &[])],
        now,
    );
    let second = apply(
        conn,
        vec![create("Second", TicketType::Task, Some(&epic[0]), &[])],
        now,
    );
    edges::add(conn, &second[0], &first[0], EdgeKind::Blocks).unwrap();
    apply(
        conn,
        vec![Operation::Defer {
            id: first[0].clone(),
            until: now.plus_seconds(3_600.0),
        }],
        now,
    );
    (epic[0].clone(), first[0].clone())
}

#[test]
fn an_epic_whose_first_ticket_is_deferred_to_a_later_time_is_not_stuck() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    deferred_first_ticket(&mut conn, clock.now());
    assert!(
        upkeep
            .pass(&mut conn, clock.now())
            .unwrap()
            .tickets_filed
            .is_empty()
    );
}

#[test]
fn an_epic_whose_deferred_first_ticket_needs_a_person_is_still_stuck() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let (epic, first) = deferred_first_ticket(&mut conn, clock.now());
    apply(&mut conn, vec![label(&first, "needs:person")], clock.now());
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.tickets_filed.len(), 1);
    assert!(
        ticket(&conn, &report.tickets_filed[0])
            .title
            .contains(&epic)
    );
}

#[test]
fn a_loop_through_a_parent_link_is_reported() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let ids = apply(
        &mut conn,
        vec![
            create("A", TicketType::Task, None, &[]),
            create("Parent", TicketType::Task, None, &[]),
        ],
        clock.now(),
    );
    let child = apply(
        &mut conn,
        vec![create("Child", TicketType::Task, Some(&ids[1]), &[])],
        clock.now(),
    );
    // A waits on Child, and Child waits on A through its parent's dependency on A.
    edges::add(&conn, &ids[0], &child[0], EdgeKind::Blocks).unwrap();
    edges::add(&conn, &ids[1], &ids[0], EdgeKind::Blocks).unwrap();
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.tickets_filed.len(), 1);
    let filed = ticket(&conn, &report.tickets_filed[0]);
    assert!(filed.labels.contains(&"graph-repair".to_owned()));
    assert!(
        filed.title.contains(&ids[0]) && filed.title.contains(&child[0]),
        "{}",
        filed.title
    );
}

/// A tip that waits on checks only another system's machines can run holds `master` back: its
/// ticket is filed open, and a ticket still waiting for a person that holds back one of those
/// checks is released.
#[test]
fn a_tip_waiting_on_checks_files_open_and_releases_tickets_holding_them() {
    use ignite_core::config::Os;
    use ignite_core::ids::{CheckName, Commit, MachineId};
    use ignite_core::protocol::hub::{IncompleteReason, IncompleteReport, TipWaiting};

    use super::filing::UPKEEP;
    use super::stuck;

    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let held = CheckName::new("rust:windows_paths").unwrap();
    // Each report's output differs once check names are taken out, so each is its own cause.
    let incomplete = |check: &CheckName, output: &str| IncompleteReport {
        check: check.clone(),
        machine: MachineId::new("m-3").unwrap(),
        host: "cygnus".to_owned(),
        platform: Some(Os::Windows),
        attempts: 2,
        reason: IncompleteReason::Hung,
        commit: Commit::new("abcd").unwrap(),
        output: output.to_owned(),
        checks: vec![check.clone()],
        count: 1,
        product: None,
        holds_tip: false,
    };
    let waited = stuck::incomplete(
        &mut conn,
        UPKEEP,
        &incomplete(&held, "paths hung"),
        clock.now(),
    )
    .unwrap();
    let other = CheckName::new("rust:other").unwrap();
    let unrelated = stuck::incomplete(
        &mut conn,
        UPKEEP,
        &incomplete(&other, "other hung"),
        clock.now(),
    )
    .unwrap();
    assert_ne!(waited.ticket, unrelated.ticket);
    for id in [&waited.ticket, &unrelated.ticket] {
        assert_eq!(ticket(&conn, id).status, Status::PendingApproval);
    }

    let filed = stuck::tip_waiting(
        &mut conn,
        UPKEEP,
        &TipWaiting {
            commit: Commit::new("abcd").unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            platform: Os::Windows,
            checks: vec![held],
            waited_s: 3_600.0,
            unrunnable: Vec::new(),
        },
        clock.now(),
    )
    .unwrap();
    assert_eq!(ticket(&conn, &filed[0].ticket).status, Status::Open);
    assert_eq!(ticket(&conn, &waited.ticket).status, Status::Open);
    assert_eq!(
        ticket(&conn, &unrelated.ticket).status,
        Status::PendingApproval
    );
}

/// Claims a ticket for session `s-1` on machine `m-1` in tree `tree-01`, and returns its ID.
fn held_by_s1(conn: &mut rusqlite::Connection, now: Timestamp) -> String {
    let work = apply(conn, vec![create("Work", TicketType::Task, None, &[])], now);
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = 's-1', session = 's-1',
         machine = 'm-1', tree = 'tree-01', claimed_at = ?2 WHERE id = ?1",
        rusqlite::params![work[0], now.to_string()],
    )
    .unwrap();
    work[0].clone()
}

fn set_title(conn: &rusqlite::Connection, title: &str, now: Timestamp) {
    hub::session_titles::record(conn, "s-1", title, now).unwrap();
}

fn set_worker(conn: &rusqlite::Connection, ticket: &str, state: &str, since: Timestamp) {
    conn.execute("DELETE FROM workers", []).unwrap();
    conn.execute(
        "INSERT INTO workers (machine, session, app, role, ticket, state, state_since)
         VALUES ('m-1', 's-1', 'claude', 'worker', ?1, ?2, ?3)",
        rusqlite::params![ticket, state, since.to_string()],
    )
    .unwrap();
}

/// Records that session `s-1` ran a landing gate check that ended at `at`.
fn record_command(conn: &rusqlite::Connection, at: Timestamp) {
    conn.execute(
        "INSERT INTO records (machine, session, verb, class, family, queued_s, wall_s, cpu_s,
                              peak_mb, ignite, at)
         VALUES ('m-1', 's-1', 'land', 'express', 'rust', 0, 60, 60, 100, 'v', ?1)",
        [at.to_string()],
    )
    .unwrap();
}

/// The stops waiting for machine `m-1`'s next heartbeat, which the heartbeat takes.
fn stops(conn: &rusqlite::Connection) -> Vec<StopOrder> {
    hub::shed::take_stops(conn, "m-1").unwrap()
}

fn assert_quiet(report: &super::UpkeepReport) {
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    assert!(report.released_claims.is_empty(), "{report:?}");
}

/// In the 2026-12-03 loop on cygnus, a stopped session's claim was reported to the justiciar
/// again and again while the ticket did not move. Now the hub asks the daemon to stop the
/// session, which saves its work and releases the ticket, and files nothing.
#[test]
fn a_stopped_session_is_asked_to_stop_after_thirty_minutes_and_nothing_is_filed() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    set_title(&conn, "⛔ [T1] stopped", clock.now());
    clock.advance(20.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(stops(&conn).is_empty());

    clock.advance(15.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    let ordered = stops(&conn);
    assert_eq!(ordered.len(), 1);
    let order = &ordered[0];
    assert_eq!(order.ticket.as_str(), held);
    assert_eq!(order.session.as_str(), "s-1");
    assert_eq!(order.by, "the hub");
    assert!(!order.discard);
    assert!(order.reason.contains("35 min"), "{}", order.reason);
    assert!(order.reason.contains("⛔"), "{}", order.reason);
    assert_eq!(
        order.claim.as_ref().map(|claim| claim.tree.as_str()),
        Some("tree-01")
    );
    assert_eq!(ticket(&conn, &held).status, Status::InProgress);

    // The daemon releases the claim, as `ignite pool stop` does, and the record of the stop is
    // forgotten with it.
    clock.advance(60.0);
    conn.execute(
        "UPDATE tickets SET status = 'open', assignee = NULL, session = NULL, machine = NULL,
         tree = NULL, claimed_at = NULL WHERE id = ?1",
        [&held],
    )
    .unwrap();
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(stops(&conn).is_empty());
    assert_eq!(hub::shed::upkeep_stop(&conn, &held).unwrap(), None);
}

/// When the daemon has not released the claim 30 minutes after the hub asked, the hub
/// releases it itself, with a comment, and the daemon's next heartbeat finds the ticket gone.
#[test]
fn an_unanswered_stop_is_followed_by_a_release_at_the_hub() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    set_worker(&conn, &held, "idle", clock.now());
    clock.advance(35.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    let ordered = stops(&conn);
    assert_eq!(ordered.len(), 1);
    assert!(ordered[0].reason.contains("idle"), "{}", ordered[0].reason);

    // A pass before the wait is over asks nothing again.
    clock.advance(20.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(stops(&conn).is_empty());

    clock.advance(11.0 * 60.0);
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    assert_eq!(report.released_claims, std::slice::from_ref(&held));
    let released = ticket(&conn, &held);
    assert_eq!(released.status, Status::Open);
    assert_eq!(released.assignee, None);
    assert_eq!(released.session, None);
    assert_eq!(released.machine, None);
    let comments = hub::tickets::comments(&conn, &held).unwrap();
    let text = &comments.last().unwrap().text;
    assert!(
        text.starts_with("Released by the hub: session s-1"),
        "{text}"
    );
    assert!(
        text.contains("asked machine m-1 to stop the session"),
        "{text}"
    );
    assert!(text.contains("31 min later"), "{text}");
    let worker: (Option<String>, String) = conn
        .query_row("SELECT ticket, state FROM workers", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(worker, (None, "idle".to_owned()));
    assert_eq!(hub::shed::upkeep_stop(&conn, &held).unwrap(), None);
}

/// A claim with no machine has no daemon to ask, so the hub releases it as soon as it is
/// stale.
#[test]
fn a_stale_claim_with_no_machine_is_released_at_the_hub() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    conn.execute("UPDATE tickets SET machine = NULL WHERE id = ?1", [&held])
        .unwrap();
    clock.advance(5.0 * 3_600.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    clock.advance(2.0 * 3_600.0);
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    assert_eq!(report.released_claims, std::slice::from_ref(&held));
    let comments = hub::tickets::comments(&conn, &held).unwrap();
    let text = &comments.last().unwrap().text;
    assert!(text.contains("held the ticket for 7 hours"), "{text}");
    assert!(text.contains("no worker to stop"), "{text}");
}

#[test]
fn a_working_session_with_no_recent_command_is_asked_to_stop_at_six_hours() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    set_title(&conn, "⚒️ [T1] working", clock.now());
    set_worker(&conn, &held, "working", clock.now());
    clock.advance(6.0 * 3_600.0 - 40.0 * 60.0);
    record_command(&conn, clock.now());
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(stops(&conn).is_empty());
    clock.advance(41.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    let ordered = stops(&conn);
    assert_eq!(ordered.len(), 1);
    assert!(
        ordered[0].reason.contains("6 hours and has run no command"),
        "{}",
        ordered[0].reason
    );
}

/// A session still running its landing gate after a day, as on a slow machine, is neither
/// stopped nor reported: it is one card on the dashboard until the claim ends.
#[test]
fn an_active_session_past_a_day_is_left_to_the_dashboard() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    set_worker(&conn, &held, "working", clock.now());
    clock.advance(23.0 * 3_600.0);
    record_command(&conn, clock.now());
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(active_held(&conn, clock.now()).unwrap().is_empty());

    clock.advance(2.0 * 3_600.0);
    record_command(&conn, clock.now().plus_seconds(-60.0));
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(stops(&conn).is_empty());
    assert_eq!(
        active_held(&conn, clock.now()).unwrap(),
        [(held.clone(), 25)]
    );
    assert_eq!(ticket(&conn, &held).status, Status::InProgress);
}

/// A detached run keeps its claim active while the daemon reports it running, and the claim
/// becomes stale once the run is no longer seen.
#[test]
fn a_detached_run_keeps_its_claim_active_through_completion_and_then_expires() {
    for outcome in ["finished", "stalled", "down", "reassigned", "silent"] {
        let clock = start();
        let mut conn = hub::open_in_memory().unwrap();
        let held = held_by_s1(&mut conn, clock.now());
        let started = clock.now();
        let machine = MachineRegister {
            machine: "m-1".parse().unwrap(),
            name: "test machine".to_owned(),
            os: Os::Windows,
            cores: 16,
            memory_mb: 16_384,
            families: Vec::new(),
            version: "v".to_owned(),
        };
        hub::fleet::register(&conn, &machine, started).unwrap();
        let mut beat = Heartbeat {
            booted_at: None,
            tip_activity: None,
            tip_rounds_without_verdict: None,
            machine: machine.machine,
            version: machine.version,
            workers: vec![WorkerState {
                session: "s-1".parse().unwrap(),
                app: "codex".to_owned(),
                role: WorkerRole::Worker,
                state: "working".to_owned(),
                ticket: Some(held.parse().unwrap()),
                files: Vec::new(),
                command: Some("run R-1".to_owned()),
                command_since: Some(started),
                command_running: true,
            }],
            cli_apps: Vec::new(),
            families: None,
            sample: None,
            capacity: None,
            tree_volumes: None,
        };
        clock.advance(7.0 * 3_600.0);
        hub::fleet::heartbeat(&mut conn, &beat, clock.now()).unwrap();
        assert!(release_held(&mut conn, clock.now()).unwrap().is_empty());
        assert!(stops(&conn).is_empty(), "{outcome}");

        let worker = &mut beat.workers[0];
        match outcome {
            "finished" => {
                // The worker ended its turn with the handle. The next heartbeat sees the
                // earlier, completed client request while the worker waits for its next turn.
                worker.command = Some("run --class".to_owned());
                worker.command_running = false;
                clock.advance(2.0 * 60.0);
                hub::fleet::heartbeat(&mut conn, &beat, clock.now()).unwrap();
                assert!(release_held(&mut conn, clock.now()).unwrap().is_empty());
                assert!(stops(&conn).is_empty(), "{outcome}");
                clock.advance(STOPPED_SECONDS);
                hub::fleet::heartbeat(&mut conn, &beat, clock.now()).unwrap();
            }
            "silent" => clock.advance(STOPPED_SECONDS + 1.0),
            _ => {
                if outcome == "reassigned" {
                    worker.ticket = Some("other-ticket".parse().unwrap());
                    worker.command_running = false;
                } else {
                    worker.state = outcome.to_owned();
                }
                hub::fleet::heartbeat(&mut conn, &beat, clock.now()).unwrap();
            }
        }
        assert!(release_held(&mut conn, clock.now()).unwrap().is_empty());
        let ordered = stops(&conn);
        assert_eq!(ordered.len(), 1, "{outcome}");
        assert_eq!(ordered[0].ticket.as_str(), held, "{outcome}");
    }
}

#[test]
fn a_ticket_reclaimed_ten_minutes_ago_is_not_held_even_if_first_claimed_long_ago() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let work = apply(
        &mut conn,
        vec![create("Work", TicketType::Task, None, &[])],
        clock.now(),
    );
    let claim = || Operation::Claim {
        id: work[0].clone(),
    };
    apply(&mut conn, vec![claim()], clock.now());
    apply(
        &mut conn,
        vec![Operation::Close {
            id: work[0].clone(),
            reason: "paused".to_owned(),
            include_ready: false,
        }],
        clock.now(),
    );
    clock.advance(8.0 * 3_600.0);
    apply(&mut conn, vec![claim()], clock.now());
    clock.advance(10.0 * 60.0);
    assert_eq!(ticket(&conn, &work[0]).status, Status::InProgress);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
}

/// A stop asked for one claim does not hold back the stop for the next claim of the ticket.
#[test]
fn a_new_claim_gets_its_own_stop() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    set_worker(&conn, &held, "idle", clock.now());
    clock.advance(35.0 * 60.0);
    upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(stops(&conn).len(), 1);

    clock.advance(60.0);
    conn.execute(
        "UPDATE tickets SET claimed_at = ?2 WHERE id = ?1",
        rusqlite::params![held, clock.now().to_string()],
    )
    .unwrap();
    set_worker(&conn, &held, "idle", clock.now());
    clock.advance(35.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert_eq!(stops(&conn).len(), 1);
}

/// A cloud session has no worker row: it is active while it sends command records or
/// transcript lines, so its landing gate is not stopped at six hours.
#[test]
fn a_cloud_session_sending_records_or_transcript_lines_is_active_past_six_hours() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut upkeep = Upkeep::new(None).unwrap();
    let held = held_by_s1(&mut conn, clock.now());
    conn.execute(
        "UPDATE tickets SET machine = 'cloud-s-1' WHERE id = ?1",
        [&held],
    )
    .unwrap();
    clock.advance(6.0 * 3_600.0 + 60.0);
    record_command(&conn, clock.now().plus_seconds(-600.0));
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(
        hub::shed::take_stops(&conn, "cloud-s-1")
            .unwrap()
            .is_empty()
    );

    clock.advance(25.0 * 60.0);
    conn.execute(
        "INSERT INTO transcript_lines (machine, session, ticket, turn, line_index, kind, text,
                                       at, stored_at)
         VALUES ('cloud-s-1', 's-1', ?1, 1, 0, 'assistant', 'still landing', ?2, ?2)",
        rusqlite::params![held, clock.now().plus_seconds(-60.0).to_string()],
    )
    .unwrap();
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    assert!(
        hub::shed::take_stops(&conn, "cloud-s-1")
            .unwrap()
            .is_empty()
    );

    // Silent for over 30 minutes, it is asked to stop.
    clock.advance(31.0 * 60.0);
    assert_quiet(&upkeep.pass(&mut conn, clock.now()).unwrap());
    let ordered = hub::shed::take_stops(&conn, "cloud-s-1").unwrap();
    assert_eq!(ordered.len(), 1, "{ordered:?}");
}
