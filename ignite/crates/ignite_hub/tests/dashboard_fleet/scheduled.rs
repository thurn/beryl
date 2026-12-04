use super::*;

use ignite_core::actions::{Action, ActionClass, ActionRef, Actions};

fn action(id: &str, every_minutes: Option<u32>, at: Option<&str>) -> Action {
    Action {
        id: id.to_owned(),
        label: id.to_owned(),
        machine: "jarvis".to_owned(),
        command: vec!["make".to_owned()],
        steps: Vec::new(),
        limit_minutes: 60.0,
        every_minutes,
        at: at.map(str::to_owned),
        reference: ActionRef::Staging,
        class: ActionClass::Default,
    }
}

fn fleet(conn: &Connection, actions: &Actions, private: bool) -> String {
    let request = Request {
        method: "GET".to_owned(),
        path: "/fleet".to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let site = Site {
        project: "proj",
        private,
        actions: Some(actions),
        local_offset_minutes: 0,
        ..Site::default()
    };
    let response = serve_with(conn, &request, &site, Timestamp::parse(NOW).unwrap()).unwrap();
    assert_eq!(response.status, 200);
    String::from_utf8(response.body).unwrap()
}

#[test]
fn the_private_fleet_page_lists_each_scheduled_action() {
    let conn = seeded();
    conn.execute_batch(
        "INSERT INTO action_runs (action, machine, requested_by, requested_at, state, delivered_at,
                                  updated_at, commit_sha, finished_at, message, reported) VALUES
           ('nightly', 'jarvis', 'ignite-schedule', '2026-11-17T02:00:00.000Z', 'failed',
            '2026-11-17T02:00:05.000Z', '2026-11-17T02:10:00.000Z',
            '0123456789abcdef0123456789abcdef01234567', '2026-11-17T02:10:00.000Z',
            'exited with status 1', 1);",
    )
    .unwrap();
    let actions = Actions {
        heading: "Actions".to_owned(),
        run: vec![
            action("nightly", None, Some("02:00")),
            action("sync", Some(30), None),
            action("button-only", None, None),
        ],
    };
    let page = fleet(&conn, &actions, true);
    let start = page
        .find("Scheduled commands")
        .expect("the section is shown");
    let section = &page[start..];
    let nightly = &section[section.find("nightly").unwrap()..];
    let nightly = &nightly[..nightly.find("</li>").unwrap()];
    for expected in [
        "jarvis",
        "daily 02:00",
        "Failed",
        "0123456",
        "10 h ago",
        "Next in 14 h",
    ] {
        assert!(nightly.contains(expected), "{expected} in {nightly}");
    }
    assert!(!nightly.contains("0123456789"), "{nightly}");
    let sync = &section[section.find("sync").unwrap()..];
    let sync = &sync[..sync.find("</li>").unwrap()];
    for expected in ["every 30 min", "Never run", "Next due now"] {
        assert!(sync.contains(expected), "{expected} in {sync}");
    }
    assert!(!page.contains("button-only"));
    // The public listener does not list them.
    assert!(!fleet(&conn, &actions, false).contains("Scheduled commands"));
}

#[test]
fn a_skipped_last_run_reads_skipped_with_its_reason() {
    let conn = seeded();
    conn.execute_batch(
        "INSERT INTO action_runs (action, machine, requested_by, requested_at, state, delivered_at,
                                  updated_at, commit_sha, finished_at, message, reported) VALUES
           ('nightly', 'jarvis', 'ignite-schedule', '2026-11-17T02:00:00.000Z', 'skipped',
            '2026-11-17T02:00:05.000Z', '2026-11-17T02:00:06.000Z',
            '0123456789abcdef0123456789abcdef01234567', '2026-11-17T02:00:06.000Z',
            'not run: master at 012345678 does not list this action yet', 1);",
    )
    .unwrap();
    let actions = Actions {
        heading: "Actions".to_owned(),
        run: vec![action("nightly", None, Some("02:00"))],
    };
    let page = fleet(&conn, &actions, true);
    let section = &page[page.find("Scheduled commands").unwrap()..];
    let nightly = &section[section.find("nightly").unwrap()..];
    let nightly = &nightly[..nightly.find("</li>").unwrap()];
    assert!(nightly.contains("Skipped"), "{nightly}");
    assert!(
        nightly.contains("does not list this action yet"),
        "{nightly}"
    );
    assert!(!nightly.contains("Failed"), "{nightly}");
}
