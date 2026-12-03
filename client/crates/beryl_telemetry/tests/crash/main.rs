//! Crash reports from Rust panics, in their own test binary because the panic hook is
//! process-wide: a panic on a thread writes one envelope to the spool, scrubbed of this
//! machine's real home folder, user name and host name; it is held until the Analytics prompt is
//! answered, sent after a yes and deleted after a no; and a sixth crash on one day is dropped.

// The shared stub server and data folders; this binary uses only part of them.
#[path = "../all/harness.rs"]
#[allow(dead_code)]
mod harness;

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use beryl_shell::Scrubber;
use beryl_telemetry::facts::Facts;
use beryl_telemetry::{Consent, CrashReports, Kind, Reporter, Telemetry};
use serde_json::{Value, json};

use crate::harness::{
    COMMIT, PATIENCE, answer, data_dir, eventually, settle, spooled, start, stub,
};

/// Tests here take turns, since every reporter shares the process's panic hook.
static TURN: Mutex<()> = Mutex::new(());

/// Reports `telemetry`'s crashes with this machine's scrubber, a journal of one record that
/// names the home folder, and the facts of a build of [`COMMIT`].
fn report(telemetry: &Telemetry, data: &Path) -> Reporter {
    let scrubber = Scrubber::for_machine(data);
    let home = home();
    let mut facts = Facts::machine();
    facts.set_build(COMMIT, "test");
    telemetry
        .report_crashes(CrashReports {
            commit: COMMIT.to_owned(),
            channel: "test".to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent: Arc::new(move || {
                json!([{ "message": "opened the journal", "data": { "path": format!("{home}/journal.jsonl") } }])
            }),
        })
        .expect("the stub is a destination")
}

/// Panics on a thread named `name` with `message`, and waits for it to end.
fn panic_on_thread(name: &str, message: String) {
    let joined = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || panic!("{message}"))
        .unwrap()
        .join();
    assert!(joined.is_err());
}

fn home() -> String {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap()
}

fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// The host name, as the operating system's own tool prints it.
fn host() -> String {
    let out = std::process::Command::new("hostname").output().unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// The event in an envelope item's body: its third line.
fn event(body: &[u8]) -> Value {
    let text = std::str::from_utf8(body).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    let header: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(header["type"], "event");
    assert_eq!(header["length"], lines[2].len());
    serde_json::from_str(lines[2]).unwrap()
}

#[test]
fn a_panic_writes_one_scrubbed_envelope() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let _reporter = report(&telemetry, &data.0);
    let (home, user, host) = (home(), user(), host());
    panic_on_thread(
        "table",
        format!("no deck at {home}/decks/wu.txt for {user} on {host}"),
    );

    let entries = telemetry.spool_folder().entries();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].kind, Kind::Envelope);
    let file = std::fs::read_to_string(&entries[0].path).unwrap();
    for (what, planted) in [
        ("home folder", &home),
        ("user name", &user),
        ("host name", &host),
    ] {
        // The scrubber leaves names of one or two letters alone (`beryl_shell::scrub`).
        if planted.chars().count() >= 3 {
            assert!(
                !file
                    .to_ascii_lowercase()
                    .contains(&planted.to_ascii_lowercase()),
                "the spooled crash names the {what}: {file}"
            );
        }
    }
    let item = telemetry.spool_folder().read(&entries[0]).unwrap();
    let event = event(&item.body);
    assert_eq!(event["release"], COMMIT);
    assert_eq!(event["environment"], "test");
    assert_eq!(event["level"], "fatal");
    assert_eq!(event["threads"]["values"][0]["name"], "table");
    assert_eq!(event["tags"]["commit"], COMMIT);
    assert_eq!(event["tags"]["channel"], "test");
    assert!(event["tags"]["platform"].is_string());
    assert_eq!(event.get("server_name"), None);
    assert_eq!(event.get("user"), None);
    assert_eq!(
        event["extra"]["journal"][0]["data"]["path"],
        "~/journal.jsonl"
    );
    let exception = &event["exception"]["values"][0];
    assert_eq!(exception["type"], "panic");
    assert!(
        exception["value"]
            .as_str()
            .unwrap()
            .starts_with("no deck at ~/decks/wu.txt for "),
        "{exception}"
    );
    assert!(
        exception["stacktrace"]["frames"]
            .as_array()
            .is_some_and(|f| !f.is_empty())
    );
    settle(&telemetry);
    assert!(
        requests.try_recv().is_err(),
        "sent before the prompt was answered"
    );
}

#[test]
fn a_held_crash_is_sent_after_a_yes() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}"), answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let _reporter = report(&telemetry, &data.0);
    panic_on_thread("held", "held until the answer".to_owned());
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 1);
    assert!(
        requests.try_recv().is_err(),
        "sent before the prompt was answered"
    );

    telemetry.set_consent(Consent::YES);
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.path, "/api/1/envelope/");
    let held = event(&request.body);
    assert_eq!(held["release"], COMMIT);
    assert_eq!(
        held["exception"]["values"][0]["value"],
        "held until the answer"
    );
    // No install id existed when it crashed, before the prompt was answered.
    assert_eq!(held["tags"].get("install"), None);
    eventually("the crash report is deleted", || spooled(&telemetry) == 0);

    // A crash after the yes carries the install id the yes made.
    panic_on_thread("after", "after a yes".to_owned());
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(
        event(&request.body)["tags"]["install"],
        telemetry.install_id().unwrap().as_str()
    );
}

#[test]
fn a_no_deletes_a_held_crash_and_writes_no_more() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let _reporter = report(&telemetry, &data.0);
    panic_on_thread("held", "held until the answer".to_owned());
    assert_eq!(spooled(&telemetry), 1);

    telemetry.set_consent(Consent::NO);
    assert_eq!(spooled(&telemetry), 0);
    panic_on_thread("after", "after a no".to_owned());
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 0);
    assert!(requests.try_recv().is_err());
}

#[test]
fn the_sixth_crash_of_a_day_is_dropped_and_the_next_day_counts_again() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, clock) = start(&data.0, Consent::default(), &origin);
    let _reporter = report(&telemetry, &data.0);
    for n in 1..=6 {
        panic_on_thread("crash", format!("crash {n}"));
    }
    assert_eq!(spooled(&telemetry), 5);

    clock.advance(std::time::Duration::from_hours(24));
    panic_on_thread("crash", "the next day".to_owned());
    assert_eq!(spooled(&telemetry), 6);
}
