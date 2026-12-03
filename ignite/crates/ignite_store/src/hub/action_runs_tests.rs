use super::*;

fn at(seconds: f64) -> Timestamp {
    Timestamp::parse("2026-11-28T10:00:00Z")
        .unwrap()
        .plus_seconds(seconds)
}

fn report(run: i64, state: RunState, step: Option<&str>) -> ActionProgress {
    ActionProgress {
        run,
        state,
        step: step.map(str::to_owned),
        commit: None,
        message: None,
        log: None,
    }
}

#[test]
fn a_run_is_delivered_once_and_records_each_step() {
    let conn = crate::hub::open_in_memory().unwrap();
    let run = request(&conn, "ipad", "m1", "derek", at(0.0))
        .unwrap()
        .unwrap();
    assert_eq!(run.state, RunState::Queued);
    assert!(take_orders(&conn, "m2", at(1.0)).unwrap().is_empty());
    let orders = take_orders(&conn, "m1", at(1.0)).unwrap();
    assert_eq!(
        orders,
        vec![ActionOrder {
            run: run.id,
            action: "ipad".to_owned()
        }]
    );
    assert!(take_orders(&conn, "m1", at(2.0)).unwrap().is_empty());

    progress(
        &conn,
        "m1",
        &report(run.id, RunState::Running, Some("Building")),
        at(2.0),
    )
    .unwrap();
    // A report with the same step only shows the machine is alive.
    progress(
        &conn,
        "m1",
        &report(run.id, RunState::Running, Some("Building")),
        at(60.0),
    )
    .unwrap();
    progress(
        &conn,
        "m1",
        &report(run.id, RunState::Running, Some("Installing")),
        at(302.0),
    )
    .unwrap();
    let mut done = report(run.id, RunState::Succeeded, None);
    done.log = Some("all good".to_owned());
    let finished = progress(&conn, "m1", &done, at(342.0)).unwrap();
    assert_eq!(finished.state, RunState::Succeeded);
    assert_eq!(finished.finished_at, Some(at(342.0)));
    assert_eq!(
        estimate(&conn, "ipad").unwrap(),
        vec![
            ("Building".to_owned(), 300.0),
            ("Installing".to_owned(), 40.0)
        ]
    );
    assert_eq!(log(&conn, run.id).unwrap().as_deref(), Some("all good"));
    // A late report changes nothing.
    let late = progress(
        &conn,
        "m1",
        &report(run.id, RunState::Failed, None),
        at(400.0),
    )
    .unwrap();
    assert_eq!(late.state, RunState::Succeeded);
}

#[test]
fn an_action_runs_once_at_a_time_beside_other_actions() {
    let conn = crate::hub::open_in_memory().unwrap();
    let first = request(&conn, "ipad", "m1", "derek", at(0.0))
        .unwrap()
        .unwrap();
    // A second request for the same action, from a press or the schedule, is refused.
    let refused = request(&conn, "ipad", "m1", "ignite-schedule", at(1.0))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.id, first.id);
    // Another action on the same machine runs at the same time.
    let beside = request(&conn, "desktop", "m1", "derek", at(1.0))
        .unwrap()
        .unwrap();
    let orders = take_orders(&conn, "m1", at(2.0)).unwrap();
    assert_eq!(
        orders.iter().map(|order| order.run).collect::<Vec<_>>(),
        vec![first.id, beside.id]
    );
    assert!(
        request(&conn, "other", "m2", "derek", at(1.0))
            .unwrap()
            .is_ok()
    );
    assert!(matches!(
        progress(
            &conn,
            "m2",
            &report(first.id, RunState::Running, None),
            at(2.0)
        ),
        Err(StoreError::Rejected(_))
    ));
}

#[test]
fn a_run_nobody_takes_or_reports_on_fails_by_itself() {
    let conn = crate::hub::open_in_memory().unwrap();
    let unclaimed = request(&conn, "ipad", "m1", "derek", at(0.0))
        .unwrap()
        .unwrap();
    let later = at(UNCLAIMED_SECONDS + 1.0);
    let run = latest(&conn, "ipad", later).unwrap().unwrap();
    assert_eq!(run.id, unclaimed.id);
    assert_eq!(run.state, RunState::Failed);
    assert_eq!(run.message.as_deref(), Some("m1 did not start the run"));

    let silent = request(&conn, "ipad", "m1", "derek", later)
        .unwrap()
        .unwrap();
    take_orders(&conn, "m1", later).unwrap();
    progress(
        &conn,
        "m1",
        &report(silent.id, RunState::Running, Some("Building")),
        later,
    )
    .unwrap();
    let run = latest(&conn, "ipad", later.plus_seconds(SILENT_SECONDS + 1.0))
        .unwrap()
        .unwrap();
    assert_eq!(run.state, RunState::Failed);
    assert_eq!(
        run.message.as_deref(),
        Some("m1 stopped reporting on the run")
    );
    assert!(run.steps[0].ended_at.is_some());
    // The failed run no longer holds the action.
    assert!(
        request(
            &conn,
            "ipad",
            "m1",
            "derek",
            later.plus_seconds(SILENT_SECONDS + 2.0)
        )
        .unwrap()
        .is_ok()
    );
}

#[test]
fn a_long_log_keeps_its_end() {
    let long = format!("é{}", "x".repeat(LOG_LIMIT));
    let tail = log_tail(&long);
    assert_eq!(tail.len(), LOG_LIMIT);
    assert!(tail.chars().all(|c| c == 'x'));
}
