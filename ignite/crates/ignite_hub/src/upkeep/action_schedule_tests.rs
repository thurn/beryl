//! Scheduled dashboard actions requested on upkeep passes.

use rusqlite::Connection;

use ignite_core::actions::{Action, ActionClass, ActionProgress, ActionRef, Actions, RunState};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, action_runs};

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
    action_runs::take_orders(conn, "m1", now).unwrap();
    let report = ActionProgress {
        run,
        state: RunState::Succeeded,
        step: None,
        commit: None,
        message: None,
        log: None,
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
