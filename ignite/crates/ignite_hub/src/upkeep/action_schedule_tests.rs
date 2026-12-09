//! Scheduled dashboard actions requested on upkeep passes.

use rusqlite::Connection;

use ignite_core::actions::{Action, ActionClass, ActionProgress, ActionRef, Actions, RunState};
use ignite_core::protocol::tickets::{Status, TicketQuery};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, action_runs, tickets};

use super::Upkeep;
use super::tests::start;

fn action(id: &str, every_minutes: Option<u32>, at: Option<&str>) -> Action {
    Action {
        id: id.to_owned(),
        label: id.to_owned(),
        machine: "m1".to_owned(),
        command: vec!["make".to_owned()],
        steps: Vec::new(),
        limit_minutes: 60.0,
        every_minutes,
        at: at.map(str::to_owned),
        reference: ActionRef::Staging,
        class: ActionClass::Default,
    }
}

fn upkeep(run: Vec<Action>) -> Upkeep {
    Upkeep::new(None)
        .unwrap()
        .with_actions(Actions {
            heading: "Actions".to_owned(),
            run,
        })
        .with_local_offset(|| 0)
}

fn pass(upkeep: &mut Upkeep, conn: &mut Connection, now: Timestamp) -> Vec<i64> {
    upkeep.pass(conn, now).unwrap().actions_requested
}

fn finish(conn: &Connection, run: i64, now: Timestamp) {
    end(conn, run, RunState::Succeeded, now);
}

fn end(conn: &Connection, run: i64, state: RunState, now: Timestamp) {
    action_runs::take_orders(conn, "m1", now).unwrap();
    let report = ActionProgress {
        run,
        state,
        step: None,
        commit: None,
        message: (state == RunState::Failed).then(|| "exited with status 1".to_owned()),
        log: Some(format!("{}\nerror: upload refused\n", "x".repeat(10_000))),
    };
    action_runs::progress(conn, "m1", &report, now).unwrap();
}

#[test]
fn a_due_action_is_requested_once_and_not_while_its_run_is_open() {
    let mut conn = hub::open_in_memory().unwrap();
    let t0 = start().now();
    let mut upkeep = upkeep(vec![
        action("hourly", Some(60), None),
        action("button", None, None),
    ]);
    let first = pass(&mut upkeep, &mut conn, t0);
    assert_eq!(first.len(), 1);
    let run = action_runs::get(&conn, first[0]).unwrap().unwrap();
    assert_eq!(
        (run.action.as_str(), run.requested_by.as_str()),
        ("hourly", "ignite-schedule")
    );
    // The next pass, a minute later, requests nothing: the run is open and not yet due.
    assert!(pass(&mut upkeep, &mut conn, t0.plus_seconds(60.0)).is_empty());
    // An hour on, the run is due again but still open, so nothing is requested.
    action_runs::take_orders(&conn, "m1", t0.plus_seconds(60.0)).unwrap();
    let running = ActionProgress {
        run: run.id,
        state: RunState::Running,
        step: None,
        commit: None,
        message: None,
        log: None,
    };
    let hour = t0.plus_seconds(3_600.0);
    action_runs::progress(&conn, "m1", &running, hour).unwrap();
    assert!(pass(&mut upkeep, &mut conn, hour).is_empty());
    // Once it ends, the next run is requested.
    finish(&conn, run.id, hour.plus_seconds(10.0));
    assert_eq!(
        pass(&mut upkeep, &mut conn, hour.plus_seconds(20.0)).len(),
        1
    );
}

#[test]
fn a_daily_action_runs_beside_another_action_on_its_machine() {
    let mut conn = hub::open_in_memory().unwrap();
    // 12:00 UTC: the daily time has passed today.
    let t0 = start().now();
    let pressed = action_runs::request(&conn, "button", "m1", "derek", t0)
        .unwrap()
        .unwrap();
    let mut upkeep = upkeep(vec![
        action("nightly", None, Some("02:00")),
        action("button", None, None),
    ]);
    let requested = pass(&mut upkeep, &mut conn, t0);
    assert_eq!(requested.len(), 1);
    assert_ne!(requested[0], pressed.id);
    let orders = action_runs::take_orders(&conn, "m1", t0).unwrap();
    assert_eq!(orders.len(), 2);
    finish(&conn, requested[0], t0.plus_seconds(60.0));
    // Done for today; tomorrow at 02:00 the next is due.
    assert!(pass(&mut upkeep, &mut conn, t0.plus_seconds(13.0 * 3_600.0)).is_empty());
    assert_eq!(
        pass(&mut upkeep, &mut conn, t0.plus_seconds(14.0 * 3_600.0)).len(),
        1
    );
}

#[test]
fn a_failed_scheduled_run_files_one_ticket_and_later_failures_comment() {
    let mut conn = hub::open_in_memory().unwrap();
    let t0 = start().now();
    let mut upkeep = upkeep(vec![action("nightly", Some(60), None)]);
    // A person presses the button, and the run fails: the settings menu shows it, so nothing
    // is filed.
    let pressed = action_runs::request(&conn, "nightly", "m1", "derek", t0)
        .unwrap()
        .unwrap();
    end(&conn, pressed.id, RunState::Failed, t0.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, t0.plus_seconds(20.0)).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    // The press counts as the last request, so the schedule's run comes an hour later.
    let hour = t0.plus_seconds(3_600.0);
    let first = pass(&mut upkeep, &mut conn, hour);
    end(&conn, first[0], RunState::Failed, hour.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, hour.plus_seconds(20.0)).unwrap();
    assert_eq!(report.tickets_filed.len(), 1, "{report:?}");
    let id = report.tickets_filed[0].clone();
    let ticket = tickets::load(&conn, &id).unwrap().unwrap();
    assert!(ticket.labels.contains(&"schedule:nightly".to_owned()));
    let body = ticket.body.clone();
    assert!(body.contains("error: upload refused"), "{body}");
    assert!(body.contains("exited with status 1"), "{body}");
    // Only the end of the output: the 10,000 bytes before it are cut to the last 4 KiB.
    assert!(body.len() < 5_000, "{}", body.len());
    // The same run is never reported twice.
    assert!(
        upkeep
            .pass(&mut conn, hour.plus_seconds(30.0))
            .unwrap()
            .tickets_filed
            .is_empty()
    );
    // The next scheduled run fails too: a comment on the open ticket, and no new ticket.
    let two = t0.plus_seconds(2.0 * 3_600.0);
    let second = pass(&mut upkeep, &mut conn, two);
    end(&conn, second[0], RunState::Failed, two.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, two.plus_seconds(20.0)).unwrap();
    assert_eq!(report.tickets_filed, vec![id.clone()]);
    assert_eq!(tickets::comments(&conn, &id).unwrap().len(), 1);
    let open: Vec<_> = tickets::list(&conn, &TicketQuery::default(), two)
        .unwrap()
        .into_iter()
        .filter(|t| t.labels.contains(&"schedule:nightly".to_owned()))
        .collect();
    assert_eq!(open.len(), 1);
    // A later run succeeds, and upkeep closes the ticket once the action has stayed clear.
    let three = t0.plus_seconds(3.0 * 3_600.0);
    let third = pass(&mut upkeep, &mut conn, three);
    finish(&conn, third[0], three.plus_seconds(10.0));
    upkeep.pass(&mut conn, three.plus_seconds(20.0)).unwrap();
    let ticket = tickets::load(&conn, &id).unwrap().unwrap();
    assert_eq!(ticket.status, Status::Open);
    let report = upkeep.pass(&mut conn, three.plus_seconds(3_700.0)).unwrap();
    assert_eq!(report.tickets_closed, vec![id.clone()]);
}

/// A run whose machine never takes it is lost, not failed by its command: alone it files
/// nothing, because a machine that stays silent has its own "stopped reporting" ticket. A
/// second lost run in a row files, since then the action itself may be what keeps the machine
/// from running it.
#[test]
fn a_run_nobody_takes_files_only_when_the_run_before_it_failed() {
    let mut conn = hub::open_in_memory().unwrap();
    let t0 = start().now();
    let mut upkeep = upkeep(vec![action("nightly", Some(60), None)]);
    assert_eq!(pass(&mut upkeep, &mut conn, t0).len(), 1);
    // Its machine never takes the run, so the hub counts it as failed after ten minutes.
    let report = upkeep.pass(&mut conn, t0.plus_seconds(660.0)).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    let hour = t0.plus_seconds(3_600.0);
    assert_eq!(pass(&mut upkeep, &mut conn, hour).len(), 1);
    let report = upkeep.pass(&mut conn, hour.plus_seconds(660.0)).unwrap();
    assert_eq!(report.tickets_filed.len(), 1, "{report:?}");
    let ticket = tickets::load(&conn, &report.tickets_filed[0])
        .unwrap()
        .unwrap();
    assert!(ticket.body.contains("m1 did not start the run"));
}

/// A run whose machine stops reporting on it, as when its daemon restarts in the middle, files
/// nothing when the run before it succeeded, and the next run's success leaves nothing behind.
#[test]
fn a_run_lost_in_a_daemon_restart_files_nothing() {
    let mut conn = hub::open_in_memory().unwrap();
    let t0 = start().now();
    let mut upkeep = upkeep(vec![action("nightly", Some(60), None)]);
    let first = pass(&mut upkeep, &mut conn, t0);
    finish(&conn, first[0], t0.plus_seconds(10.0));
    let hour = t0.plus_seconds(3_600.0);
    let second = pass(&mut upkeep, &mut conn, hour);
    action_runs::take_orders(&conn, "m1", hour).unwrap();
    // The machine took the run and then went quiet for more than five minutes.
    let report = upkeep.pass(&mut conn, hour.plus_seconds(400.0)).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    let lost = action_runs::get(&conn, second[0]).unwrap().unwrap();
    assert_eq!(lost.state, RunState::Failed);
    assert!(action_runs::lost(&lost), "{lost:?}");
    // A command that fails is never lost, and files at once.
    let two = t0.plus_seconds(2.0 * 3_600.0);
    let third = pass(&mut upkeep, &mut conn, two);
    end(&conn, third[0], RunState::Failed, two.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, two.plus_seconds(20.0)).unwrap();
    assert_eq!(report.tickets_filed.len(), 1, "{report:?}");
}

/// A run that the daemon skipped, because the commit it checked out does not list the action
/// yet, files no ticket, and does not count as the success that would close an open one.
#[test]
fn a_skipped_scheduled_run_files_nothing_and_keeps_a_ticket_open() {
    let mut conn = hub::open_in_memory().unwrap();
    let t0 = start().now();
    let mut upkeep = upkeep(vec![action("nightly", Some(60), None)]);
    let first = pass(&mut upkeep, &mut conn, t0);
    end(&conn, first[0], RunState::Skipped, t0.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, t0.plus_seconds(20.0)).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    // A real failure an hour later files a ticket; a skipped run after it leaves it open.
    let hour = t0.plus_seconds(3_600.0);
    let second = pass(&mut upkeep, &mut conn, hour);
    end(&conn, second[0], RunState::Failed, hour.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, hour.plus_seconds(20.0)).unwrap();
    assert_eq!(report.tickets_filed.len(), 1, "{report:?}");
    let id = report.tickets_filed[0].clone();
    let two = t0.plus_seconds(2.0 * 3_600.0);
    let third = pass(&mut upkeep, &mut conn, two);
    end(&conn, third[0], RunState::Skipped, two.plus_seconds(10.0));
    let report = upkeep.pass(&mut conn, two.plus_seconds(3_700.0)).unwrap();
    assert!(report.tickets_filed.is_empty(), "{report:?}");
    assert!(report.tickets_closed.is_empty(), "{report:?}");
    let ticket = tickets::load(&conn, &id).unwrap().unwrap();
    assert_eq!(ticket.status, Status::Open);
}
