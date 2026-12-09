//! The landings freeze that upkeep declares when `master` falls six hours behind.

use rusqlite::{Connection, params};

use ignite_core::config::Rules;
use ignite_core::fakes::FakeClock;
use ignite_core::ids::TicketId;
use ignite_core::protocol::emergency::{EMERGENCY_LASTS_S, Emergency, EmergencyScope};
use ignite_core::protocol::hub::CheckState;
use ignite_core::protocol::tickets::{Operation, Status, TicketType};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, emergency};

use super::filing::Change;
use super::freeze::{self, FREEZE_SECONDS, FREEZE_SESSION};
use super::tests::{all_tickets, apply, comment_count, create, start, ticket};

/// Records a landing of a new ticket at `clock`'s time and returns the ticket.
fn landing(conn: &mut Connection, clock: &FakeClock) -> String {
    let id = apply(
        conn,
        vec![create("work", TicketType::Task, None, &[])],
        clock.now(),
    )
    .remove(0);
    conn.execute(
        "UPDATE tickets SET landed_at = ?1 WHERE id = ?2",
        params![clock.now().to_string(), id],
    )
    .unwrap();
    id
}

/// A new open ticket carrying `label`.
fn labelled(conn: &mut Connection, clock: &FakeClock, label: &str) -> String {
    let id = apply(
        conn,
        vec![create(label, TicketType::Bug, None, &[])],
        clock.now(),
    )
    .remove(0);
    let op = Operation::Update {
        id: id.clone(),
        set: None,
        add_labels: vec![label.to_owned()],
        remove_labels: Vec::new(),
        set_meta: std::collections::BTreeMap::default(),
        unset_meta: Vec::new(),
    };
    apply(conn, vec![op], clock.now());
    id
}

/// Records that tip verification moved `master` at `clock`'s time.
fn verify(conn: &Connection, clock: &FakeClock, commit: &str) {
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, verified, state) VALUES (?1, ?2, ?2, 'verified')",
        params![commit, clock.now().to_string()],
    )
    .unwrap();
}

fn in_force(conn: &Connection, clock: &FakeClock) -> Option<Emergency> {
    emergency::in_force(conn, clock.now()).unwrap()
}

fn id(ticket: &str) -> TicketId {
    TicketId::new(ticket).unwrap()
}

/// The tickets `ticket` depends on.
fn waits_on(conn: &Connection, ticket: &str) -> Vec<String> {
    conn.prepare("SELECT dst FROM edges WHERE src = ?1 ORDER BY dst")
        .unwrap()
        .query_map([ticket], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The open postmortem tickets, which upkeep files for every six-hour stall.
fn postmortems(conn: &Connection, clock: &FakeClock) -> Vec<String> {
    all_tickets(conn, clock.now())
        .into_iter()
        .filter(|t| t.status != Status::Closed && t.title.starts_with("Postmortem: "))
        .map(|t| t.id.to_string())
        .collect()
}

#[test]
fn six_hours_of_lag_freezes_landings_except_for_fixes() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let stuck = landing(&mut conn, &clock);
    let regression = labelled(&mut conn, &clock, "regression");
    clock.advance(FREEZE_SECONDS - 60.0);
    assert_eq!(
        freeze::pass(&mut conn, &Rules::default(), clock.now())
            .unwrap()
            .filed,
        []
    );
    assert_eq!(in_force(&conn, &clock), None);

    clock.advance(120.0);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(report.frozen);
    assert_eq!(report.filed.len(), 2);
    let frozen = in_force(&conn, &clock).expect("landings are frozen");
    assert_eq!(frozen.scope, EmergencyScope::Landings);
    assert_eq!(frozen.session.as_str(), FREEZE_SESSION);
    assert_eq!(frozen.ticket.as_str(), report.filed[0].ticket);

    let filed = ticket(&conn, &report.filed[0].ticket);
    assert!(filed.id.as_str().starts_with('J'), "{}", filed.id);
    assert_eq!(filed.priority, 0);
    assert_eq!(filed.status, Status::Open);
    assert!(filed.labels.contains(&"justiciar".to_owned()));
    assert!(filed.body.contains(&stuck), "{}", filed.body);

    // The postmortem waits on the freeze's ticket, and its fixes to Ignite may land.
    let postmortem = ticket(&conn, &report.filed[1].ticket);
    assert_eq!(postmortems(&conn, &clock), [postmortem.id.to_string()]);
    assert_eq!(postmortem.priority, 1);
    assert_eq!(postmortem.status, Status::Open);
    assert!(postmortem.labels.contains(&"justiciar".to_owned()));
    assert!(postmortem.body.contains(&stuck), "{}", postmortem.body);
    assert_eq!(
        waits_on(&conn, postmortem.id.as_str()),
        [filed.id.to_string()]
    );
    assert!(frozen.allows(&postmortem.id, "land"));

    // Daemons refuse `land` to every ticket the emergency does not allow.
    assert!(frozen.allows(&id(&regression), "land"));
    assert!(frozen.allows(&frozen.ticket, "land"));
    let ordinary = landing(&mut conn, &clock);
    assert!(!frozen.allows(&id(&ordinary), "land"));
}

#[test]
fn a_master_lag_freeze_owns_recovery_until_it_ends() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    assert!(
        freeze::pass(&mut conn, &Rules::default(), clock.now())
            .unwrap()
            .frozen
    );
    assert!(
        super::justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .is_empty()
    );

    // Ending the emergency early restores ordinary lag escalation for the same stall.
    emergency::clear(&conn).unwrap();
    assert!(
        !freeze::pass(&mut conn, &Rules::default(), clock.now())
            .unwrap()
            .frozen
    );
    assert_eq!(
        super::justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_switched_off_regression_cannot_explain_master_lag() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(super::justiciar::MASTER_LAG_SECONDS);
    let regression = labelled(&mut conn, &clock, "regression");
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('unit:broken', ?1, 'bbbbbbb', 'aaaaaaa', 'open')",
        [&regression],
    )
    .unwrap();
    hub::checks::set_state(&conn, "unit:broken", CheckState::Off).unwrap();

    let filed = super::justiciar::master_lag(&mut conn, clock.now()).unwrap();
    assert_eq!(filed.len(), 1);
    assert_ne!(filed[0].ticket, regression);
    assert_eq!(comment_count(&conn, &regression), 0);
}

#[test]
fn the_freeze_is_renewed_past_its_lapse_and_allows_new_fixes() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    let declared = in_force(&conn, &clock).unwrap();

    let incident = labelled(&mut conn, &clock, "incident");
    for _ in 0..3 {
        clock.advance(EMERGENCY_LASTS_S / 2.0);
        freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    }
    let renewed = in_force(&conn, &clock).expect("still frozen after the first two hours");
    assert_eq!(renewed.declared_at, declared.declared_at);
    assert_eq!(renewed.renewed_at, clock.now());
    assert!(renewed.allows(&id(&incident), "land"));
}

#[test]
fn landings_resume_once_master_holds_every_landing_before_the_freeze() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    let frozen = report.filed[0].ticket.clone();

    // A fix lands during the freeze, and `master` reaches a tip before it.
    clock.advance(600.0);
    landing(&mut conn, &clock);
    clock.advance(60.0);
    verify(&conn, &clock, "aaaaaaa");
    clock.advance(60.0);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(report.lifted);
    assert_eq!(in_force(&conn, &clock), None);
    // No worker holds the ticket, so upkeep closes it.
    assert_eq!(ticket(&conn, &frozen).status, Status::Closed);
    assert_eq!(comment_count(&conn, &frozen), 1);
}

/// A landing under the freeze's ticket leaves it open until `master` catches up, and a worker
/// that holds it when `master` does keeps it, to close after recording its mitigations.
#[test]
fn the_freeze_ticket_stays_open_until_master_catches_up() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    let frozen = report.filed[0].ticket.clone();
    assert!(freeze::holds_open(&conn, &frozen).unwrap());
    assert!(!freeze::holds_open(&conn, &report.filed[1].ticket).unwrap());

    conn.execute(
        "UPDATE tickets SET assignee = 'local_j', status = 'in_progress' WHERE id = ?1",
        [&frozen],
    )
    .unwrap();
    verify(&conn, &clock, "aaaaaaa");
    clock.advance(60.0);
    assert!(
        freeze::pass(&mut conn, &Rules::default(), clock.now())
            .unwrap()
            .lifted
    );
    assert!(!freeze::holds_open(&conn, &frozen).unwrap());
    assert_ne!(ticket(&conn, &frozen).status, Status::Closed);
    assert_eq!(comment_count(&conn, &frozen), 1);
}

#[test]
fn a_freeze_a_session_ended_is_not_declared_again_for_the_same_stall() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    // `ignite emergency end` from the ticket's worker.
    emergency::clear(&conn).unwrap();
    clock.advance(3600.0);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert_eq!(report.filed, []);
    assert_eq!(in_force(&conn, &clock), None);

    // Once `master` catches up, a later stall freezes landings again.
    verify(&conn, &clock, "aaaaaaa");
    clock.advance(60.0);
    freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(in_force(&conn, &clock).is_some());
}

#[test]
fn another_emergency_in_force_is_left_alone() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    let incident = labelled(&mut conn, &clock, "incident");
    let declared = Emergency {
        ticket: id(&incident),
        session: ignite_core::ids::SessionId::new("local_i").unwrap(),
        machine: ignite_core::ids::MachineId::new("m-1").unwrap(),
        declared_at: clock.now(),
        renewed_at: clock.now(),
        scope: EmergencyScope::All,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    clock.advance(FREEZE_SECONDS);
    let declared = Emergency {
        declared_at: clock.now(),
        renewed_at: clock.now(),
        ..declared
    };
    emergency::impose(&conn, &declared).unwrap();
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(!report.frozen);
    assert_eq!(in_force(&conn, &clock), Some(declared));
    assert_postmortem_without_freeze(&mut conn, &Rules::default(), &clock, &report.filed);
}

/// A stall that did not freeze landings still gets one postmortem, which later passes leave be.
fn assert_postmortem_without_freeze(
    conn: &mut Connection,
    rules: &Rules,
    clock: &FakeClock,
    filed: &[super::filing::Filed],
) {
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].change, Change::Created);
    let postmortem = ticket(conn, &filed[0].ticket);
    assert!(
        postmortem.title.starts_with("Postmortem: "),
        "{}",
        postmortem.title
    );
    assert!(
        postmortem.body.contains("did not freeze"),
        "{}",
        postmortem.body
    );
    assert_eq!(waits_on(conn, postmortem.id.as_str()), Vec::<String>::new());
    clock.advance(600.0);
    let again = freeze::pass(conn, rules, clock.now()).unwrap();
    assert!(again.filed.iter().all(|f| f.change == Change::Unchanged));
    assert_eq!(postmortems(conn, clock), [postmortem.id.to_string()]);
}

#[test]
fn a_tip_waiting_on_a_silent_machine_does_not_freeze_landings() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    conn.execute(
        "INSERT INTO machines (id, name, os, cores, memory_mb, families, version, last_seen)
         VALUES ('m-2', 'cygnus', 'windows', 8, 16000, '[]', 'v1', ?1)",
        [clock.now().to_string()],
    )
    .unwrap();
    landing(&mut conn, &clock);
    clock.advance(60.0);
    conn.execute(
        "INSERT INTO tips (commit_sha, seen, state) VALUES ('bbbbbbb', ?1, 'verifying')",
        [clock.now().to_string()],
    )
    .unwrap();
    clock.advance(FREEZE_SECONDS);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(!report.frozen);
    assert_eq!(in_force(&conn, &clock), None);
    assert_postmortem_without_freeze(&mut conn, &Rules::default(), &clock, &report.filed);
}

fn switch_freeze_off(conn: &mut Connection, now: ignite_core::time::Timestamp) {
    let mut settings = hub::fleet_settings::settings(conn).unwrap();
    let version = settings.version;
    settings.freeze_landings = Some(false);
    hub::fleet_settings::put(conn, version, settings, "operator", now).unwrap();
}

/// Upkeep freezes at the configured `[rules] freeze_after_hours` delay rather than only at six
/// hours.
#[test]
fn upkeep_freezes_at_the_configured_delay() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let rules = Rules {
        freeze_after_hours: 10.0,
        ..Rules::default()
    };
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    assert!(!freeze::pass(&mut conn, &rules, clock.now()).unwrap().frozen);
    clock.advance(4.0 * 3600.0 - 60.0);
    assert!(!freeze::pass(&mut conn, &rules, clock.now()).unwrap().frozen);
    clock.advance(60.0);
    let report = freeze::pass(&mut conn, &rules, clock.now()).unwrap();
    assert!(report.frozen);
    assert!(in_force(&conn, &clock).is_some());
}

/// With the landings freeze switched off in fleet settings, a stall files only its postmortem,
/// landings go on, and the master-lag justiciar ticket keeps the recovery.
#[test]
fn a_switched_off_freeze_files_the_postmortem_and_leaves_landings_open() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    switch_freeze_off(&mut conn, clock.now());
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(!report.frozen);
    assert_eq!(in_force(&conn, &clock), None);
    let postmortem = ticket(&conn, &report.filed[0].ticket);
    assert!(
        postmortem.body.contains("ignite fleet freeze"),
        "{}",
        postmortem.body
    );
    assert_postmortem_without_freeze(&mut conn, &Rules::default(), &clock, &report.filed);
    assert_eq!(
        super::justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .len(),
        1
    );
}

/// A freeze in force when the operator switches it off in fleet settings is lifted at the next
/// pass, with a comment on its ticket, and the master-lag justiciar ticket takes over recovery.
#[test]
fn switching_the_freeze_off_lifts_a_freeze_in_force() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let frozen = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(frozen.frozen);
    let ticket = frozen.filed[0].ticket.clone();
    let comments = comment_count(&conn, &ticket);

    clock.advance(60.0);
    switch_freeze_off(&mut conn, clock.now());
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(report.lifted);
    assert_eq!(in_force(&conn, &clock), None);
    assert_eq!(comment_count(&conn, &ticket), comments + 1);
    assert!(!freeze::holds_open(&conn, &ticket).unwrap());
    // No worker holds the ticket, so upkeep closes it rather than leave it for the next freeze.
    assert_eq!(super::tests::ticket(&conn, &ticket).status, Status::Closed);
    assert_eq!(
        super::justiciar::master_lag(&mut conn, clock.now())
            .unwrap()
            .len(),
        1
    );

    clock.advance(60.0);
    let again = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(!again.frozen && !again.lifted);
    assert_eq!(comment_count(&conn, &ticket), comments + 1);
}

/// A stall whose landing an earlier postmortem took as a sighting, before that postmortem was
/// closed as a different cause while `master` still lacked the landing, gets a postmortem of
/// its own. On 2026-12-04 nothing filed one, because a closed ticket that holds a sighting stops
/// every later report of it.
#[test]
fn a_stall_whose_postmortem_closed_while_master_lacked_its_landing_files_a_new_one() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    switch_freeze_off(&mut conn, clock.now());
    // The first stall's postmortem is filed and left open after `master` moves.
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let first = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    let earlier = first.filed[0].ticket.clone();
    clock.advance(60.0);
    verify(&conn, &clock, "c1");

    // The second stall's landing goes onto the open postmortem as a sighting.
    clock.advance(60.0);
    let stuck = landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let second = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert_eq!(second.filed[0].ticket, earlier);
    assert_eq!(second.filed[0].change, Change::Commented);

    // The postmortem is closed as a different cause while `master` still lacks the landing.
    let close = Operation::Close {
        id: earlier.clone(),
        reason: "today's stall had a different cause".to_owned(),
        include_ready: false,
    };
    apply(&mut conn, vec![close], clock.now());
    clock.advance(600.0);
    let third = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert_eq!(third.filed[0].change, Change::Created);
    let new = ticket(&conn, &third.filed[0].ticket);
    assert_ne!(new.id.as_str(), earlier);
    assert!(new.body.contains(&stuck), "{}", new.body);
    assert!(new.body.contains(&earlier), "{}", new.body);
    assert_eq!(postmortems(&conn, &clock), [new.id.to_string()]);

    // Later passes of the same stall leave the new postmortem be.
    clock.advance(600.0);
    let fourth = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert_eq!(fourth.filed[0].ticket, new.id.to_string());
    assert_eq!(fourth.filed[0].change, Change::Unchanged);
}

/// A worker holding the freeze's ticket when the freeze is switched off keeps it, to close
/// after recording its mitigations. Switching the freeze off is the one way it ends before
/// `master` catches up. While the freeze is in force, its ticket may not be closed
/// by hand, but the postmortem may.
#[test]
fn a_held_freeze_ticket_stays_with_its_worker_when_the_freeze_is_switched_off() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    let frozen = report.filed[0].ticket.clone();
    assert!(
        freeze::close_refusal(&conn, &frozen)
            .unwrap()
            .is_some()
    );
    let postmortem = &report.filed[1].ticket;
    assert_eq!(
        freeze::close_refusal(&conn, postmortem).unwrap(),
        None
    );
    conn.execute(
        "UPDATE tickets SET assignee = 'local_j', status = 'in_progress' WHERE id = ?1",
        [&frozen],
    )
    .unwrap();

    clock.advance(60.0);
    switch_freeze_off(&mut conn, clock.now());
    assert!(
        freeze::pass(&mut conn, &Rules::default(), clock.now())
            .unwrap()
            .lifted
    );
    assert_eq!(
        super::tests::ticket(&conn, &frozen).status,
        Status::InProgress
    );
    assert_eq!(
        freeze::close_refusal(&conn, &frozen).unwrap(),
        None
    );
}

/// Each freeze gets a recovery ticket and a postmortem of its own. On 2026-12-08 a freeze
/// reopened the recovery ticket of a freeze three days earlier, which the general filer reopens
/// for a week after it closes, so the new recovery carried the old one's history and edges.
#[test]
fn freezes_within_a_week_get_their_own_recovery_and_postmortem_tickets() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    let mut seen: Vec<(String, String)> = Vec::new();
    for (round, commit) in ["aaaaaaa", "bbbbbbb", "ccccccc"].into_iter().enumerate() {
        landing(&mut conn, &clock);
        clock.advance(FREEZE_SECONDS);
        let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
        assert!(report.frozen);
        assert!(
            report
                .filed
                .iter()
                .all(|filed| filed.change == Change::Created),
            "{report:?}"
        );
        let (recovery, postmortem) = (
            report.filed[0].ticket.clone(),
            report.filed[1].ticket.clone(),
        );
        assert_eq!(in_force(&conn, &clock).unwrap().ticket.as_str(), recovery);
        assert_eq!(waits_on(&conn, &postmortem), std::slice::from_ref(&recovery));
        for (earlier, earlier_postmortem) in &seen {
            assert_ne!(earlier, &recovery);
            assert_ne!(earlier_postmortem, &postmortem);
            assert_eq!(waits_on(&conn, earlier_postmortem), std::slice::from_ref(earlier));
        }
        // A later pass and the next pass after catch-up keep this freeze's ticket.
        clock.advance(600.0);
        assert_eq!(
            freeze::pass(&mut conn, &Rules::default(), clock.now())
                .unwrap()
                .filed,
            []
        );
        assert!(freeze::holds_open(&conn, &recovery).unwrap());
        // The first freeze's recovery is still held when `master` catches up, so it stays
        // open; the others are closed by upkeep. Each postmortem is closed too.
        if round == 0 {
            conn.execute(
                "UPDATE tickets SET assignee = 'local_j', status = 'in_progress' WHERE id = ?1",
                [&recovery],
            )
            .unwrap();
        }
        verify(&conn, &clock, commit);
        clock.advance(60.0);
        assert!(
            freeze::pass(&mut conn, &Rules::default(), clock.now())
                .unwrap()
                .lifted
        );
        assert_eq!(ticket(&conn, &recovery).status == Status::Closed, round > 0);
        let close = Operation::Close {
            id: postmortem.clone(),
            reason: "found the cause".to_owned(),
            include_ready: false,
        };
        apply(&mut conn, vec![close], clock.now());
        seen.push((recovery, postmortem));
        clock.advance(3600.0);
    }
    // The held first recovery ticket took no comment from the later freezes.
    assert_eq!(comment_count(&conn, &seen[0].0), 1);
    assert_eq!(ticket(&conn, &seen[1].0).status, Status::Closed);
}

/// A freeze stored by an older hub, whose emergency carries no end condition, keeps its
/// recovery ticket: upkeep renews it on that ticket and files nothing new.
#[test]
fn a_freeze_stored_by_an_older_hub_keeps_its_recovery_ticket() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    let recovery = labelled(&mut conn, &clock, "justiciar");
    clock.advance(FREEZE_SECONDS);
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('master_freeze', ?1)",
        [serde_json::json!({"ticket": recovery, "since": clock.now()}).to_string()],
    )
    .unwrap();
    emergency::impose(
        &conn,
        &Emergency {
            ticket: id(&recovery),
            session: ignite_core::ids::SessionId::new(FREEZE_SESSION).unwrap(),
            machine: ignite_core::ids::MachineId::new("hub").unwrap(),
            declared_at: clock.now(),
            renewed_at: clock.now(),
            scope: EmergencyScope::Landings,
            allowed: Vec::new(),
            until_master_holds: None,
        },
    )
    .unwrap();
    clock.advance(EMERGENCY_LASTS_S - 60.0);
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert_eq!(report.filed, []);
    clock.advance(120.0);
    assert_eq!(in_force(&conn, &clock).unwrap().ticket.as_str(), recovery);
    assert!(freeze::close_refusal(&conn, &recovery).unwrap().is_some());
}

/// A freeze a session ended keeps its recovery ticket open until `master` catches up. Switching
/// the freeze off afterwards still closes that ticket when no worker holds it, as it does for a
/// freeze still in force, so no recovery ticket outlives its freeze unnoticed.
#[test]
fn switching_off_a_freeze_a_session_ended_closes_its_unheld_recovery_ticket() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    landing(&mut conn, &clock);
    clock.advance(FREEZE_SECONDS);
    let recovery = freeze::pass(&mut conn, &Rules::default(), clock.now())
        .unwrap()
        .filed[0]
        .ticket
        .clone();
    emergency::clear(&conn).unwrap();
    assert!(freeze::close_refusal(&conn, &recovery).unwrap().is_some());

    clock.advance(60.0);
    switch_freeze_off(&mut conn, clock.now());
    let report = freeze::pass(&mut conn, &Rules::default(), clock.now()).unwrap();
    assert!(!report.lifted);
    assert_eq!(ticket(&conn, &recovery).status, Status::Closed);
    assert_eq!(freeze::close_refusal(&conn, &recovery).unwrap(), None);
}
