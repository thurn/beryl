//! The placement test on `POST /batch`, with the cases seen on 2026-12-09. Ignite's code names
//! no path of the repository it serves, so the families and paths are the real ones renamed.

use std::path::PathBuf;

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::fleet::MachineState;
use ignite_core::ids::MachineId;
use ignite_core::manifest::Manifest;
use ignite_core::time::Timestamp;
use ignite_store::hub::{self, fleet_settings};

use crate::auth::Writer;
use crate::routes::Request;
use crate::routes::dispatch::publish_check_families;

/// The shared package harness, which both packaging families list in their `dispatch_paths`.
const HARNESS: &str = "tools/src/packaging/package_check.py";

/// The body TW0DA was first filed with: it named the shared harness by its full path, so it
/// required a macOS-only and a Linux-only packaging family at once.
const TW0DA: &str = "In `checks/script.toml`, both packaging families list the entire desktop \
                     host directory and the shared package harness \
                     (`tools/src/packaging/package_check.py`) in `dispatch_paths`. Narrow them \
                     to their platform-specific packers.";

fn now() -> Timestamp {
    "2026-12-09T08:40:00.000Z".parse().unwrap()
}

/// A hub with the two packaging families, a Mac named `mac` and a Linux machine named `box`.
fn open() -> Connection {
    let conn = hub::open_in_memory().unwrap();
    let manifest = Manifest::from_files(&[(
        PathBuf::from("script.toml"),
        format!(
            r#"
[family.native-package]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
list = "list"
run = "run"
inputs = ["client/**"]
dispatch_paths = ["client/desktop/**", "{HARNESS}", "tools/src/packaging/pack_macos.py"]

[family.windows-package]
kind = "regression"
adapter = "jsonl"
platforms = ["linux"]
list = "list"
run = "run"
inputs = ["client/**"]
dispatch_paths = ["client/desktop/**", "{HARNESS}", "tools/src/packaging/pack_windows.py"]
"#
        ),
    )])
    .unwrap();
    publish_check_families(&conn, &manifest).unwrap();
    conn.execute(
        "INSERT INTO machines (id, name, os, cores, memory_mb, families, version, last_seen)
         VALUES ('m-1', 'mac', 'macos', 8, 1, '[]', 'v', '2026-12-09T08:00:00Z'),
                ('m-2', 'box', 'linux', 8, 1, '[]', 'v', '2026-12-09T08:00:00Z')",
        [],
    )
    .unwrap();
    conn
}

fn batch(conn: &mut Connection, body: &Value) -> (u16, Value) {
    let request = Request {
        method: "POST".into(),
        path: "/batch".into(),
        query: Vec::new(),
        writer: Some(Writer {
            machine: MachineId::new("m-1").unwrap(),
            actor: "filer".into(),
        }),
        body: serde_json::to_vec(body).unwrap(),
        headers: Vec::new(),
    };
    let response = super::super::handle(conn, &request, now()).expect("a ticket route");
    (
        response.status,
        serde_json::from_slice(&response.body).unwrap(),
    )
}

fn create(fields: &Value) -> Value {
    json!({"ops": [{"op": "create", "fields": fields}]})
}

fn tickets(conn: &Connection) -> i64 {
    conn.query_row("SELECT count(*) FROM tickets", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn tw0das_original_body_is_refused_naming_both_families_and_the_path() {
    let mut conn = open();
    let (status, reply) = batch(
        &mut conn,
        &create(&json!({"title": "Unblock desktop tickets", "body": TW0DA})),
    );
    assert_eq!(status, 400, "{reply}");
    let error = reply["error"].as_str().unwrap();
    for part in [
        "No machine could ever take this ticket",
        "`native-package` (macos only, from `tools/src/packaging/package_check.py`)",
        "`windows-package` (linux only, from `tools/src/packaging/package_check.py`)",
        "name each such file by its file name rather than its path",
        "--allow-unplaceable",
    ] {
        assert!(error.contains(part), "{part} is missing from: {error}");
    }
    assert_eq!(tickets(&conn), 0, "a refused batch writes nothing");

    // Named by its file name, as TW0DA was refiled, the harness brings in neither family.
    let renamed = TW0DA.replace(
        "`tools/src/packaging/package_check.py`",
        "`package_check.py`",
    );
    let (status, reply) = batch(&mut conn, &create(&json!({"title": "t", "body": renamed})));
    assert_eq!(status, 200, "{reply}");
}

/// TPN3K was filed on 2026-12-09 with `needs_os = macos`, naming the declaration file of two
/// Linux-only families, and was reworded because its filer expected no machine to take it. An
/// ordinary ticket that requires an OS leaves the families that never run there to tip
/// verification, so a Mac takes it, and the test must agree with dispatch. A family the ticket
/// names explicitly, as a check repair does, is never left behind, so that conflict is refused.
#[test]
fn a_mac_ticket_conflicts_only_with_a_linux_family_it_names_explicitly() {
    let mut conn = open();
    let body = "Change `tools/src/packaging/pack_windows.py`.";
    let (status, reply) = batch(
        &mut conn,
        &create(&json!({"title": "t", "body": body, "needs_os": "macos"})),
    );
    assert_eq!(status, 200, "a Mac takes it: {reply}");

    let (status, reply) = batch(
        &mut conn,
        &create(&json!({"title": "t", "body": body, "needs_os": "macos",
                        "labels": ["check:windows-package"]})),
    );
    assert_eq!(status, 400, "{reply}");
    let error = reply["error"].as_str().unwrap();
    assert!(error.contains("it needs macos (needs_os)"), "{error}");
    assert!(
        error.contains("`windows-package` (linux only, from label `check:windows-package`)"),
        "{error}"
    );
}

#[test]
fn a_ticket_for_a_person_and_one_pinned_to_an_off_machine_are_accepted() {
    let mut conn = open();
    let (status, reply) = batch(
        &mut conn,
        &create(&json!({"title": "t", "body": TW0DA, "labels": ["needs:person"]})),
    );
    assert_eq!(status, 200, "{reply}");

    let mut settings = fleet_settings::settings(&conn).unwrap();
    let version = settings.version;
    settings.machines.entry("box".to_owned()).or_default().state = MachineState::Off;
    fleet_settings::put(&mut conn, version, settings, "operator", now()).unwrap();
    let body = "Change `tools/src/packaging/pack_windows.py`.";
    let (status, reply) = batch(
        &mut conn,
        &create(&json!({"title": "t", "body": body, "labels": ["machine:box"]})),
    );
    assert_eq!(status, 200, "an off machine still counts: {reply}");
}

#[test]
fn an_update_that_makes_a_ticket_unplaceable_is_refused_unless_allowed() {
    let mut conn = open();
    let (status, reply) = batch(&mut conn, &create(&json!({"title": "t", "body": "Plain."})));
    assert_eq!(status, 200, "{reply}");
    let id = reply["results"][0]["id"].as_str().unwrap().to_owned();
    let update = |allow: bool| {
        let mut body = json!({"ops": [{"op": "update", "id": id, "set": {"body": TW0DA}}]});
        if allow {
            body["allow_unplaceable"] = json!(true);
        }
        body
    };
    let (status, reply) = batch(&mut conn, &update(false));
    assert_eq!(status, 400, "{reply}");
    assert!(reply["error"].as_str().unwrap().contains(&id), "{reply}");
    let body: String = conn
        .query_row("SELECT body FROM tickets WHERE id = ?1", [&id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(body, "Plain.");

    let (status, reply) = batch(&mut conn, &update(true));
    assert_eq!(status, 200, "{reply}");
    let logged = fleet_settings::changes(&conn, 5).unwrap();
    let note = logged
        .iter()
        .find(|change| change.summary.contains("--allow-unplaceable"))
        .expect("the change log notes the override");
    assert_eq!(note.actor, "filer");
    assert!(note.summary.starts_with(&id), "{}", note.summary);
    assert!(
        note.summary.contains("`native-package`"),
        "{}",
        note.summary
    );

    // A comment changes nothing that decides where the ticket goes, so it is not refused.
    let comment = json!({"ops": [{"op": "comment", "id": id, "text": "still waiting"}]});
    assert_eq!(batch(&mut conn, &comment).0, 200);
}
