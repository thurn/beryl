//! Crash reports from Rust panics, in their own test binary because the panic hook is
//! process-wide: a panic on a thread writes one envelope to the spool, scrubbed of this
//! machine's real home folder, user name and host name; it is held until the Analytics prompt is
//! answered, sent after a yes and deleted after a no; and a sixth crash on one day is dropped.

// The shared stub server and data folders; this binary uses only part of them.
#[path = "../all/harness.rs"]
#[allow(dead_code)]
mod harness;

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use beryl_shell::Scrubber;
use beryl_telemetry::facts::Facts;
use beryl_telemetry::{Consent, CrashReports, Kind, Reporter, Telemetry};
use flate2::read::GzDecoder;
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

/// Parsed Sentry envelope: the event JSON and every attachment by filename, gunzipped.
struct ParsedEnvelope {
    event: Value,
    attachments: BTreeMap<String, String>,
}

/// Parses a Sentry envelope (envelope header line, followed by `{header}\n<length bytes>\n` items).
fn parse_envelope(body: &[u8]) -> ParsedEnvelope {
    let mut rest = body;
    let newline = rest.iter().position(|&b| b == b'\n').unwrap();
    let _envelope_header: Value = serde_json::from_slice(&rest[..newline]).unwrap();
    rest = &rest[newline + 1..];

    let mut event = None;
    let mut attachments = BTreeMap::new();
    while !rest.is_empty() {
        let newline = rest.iter().position(|&b| b == b'\n').unwrap();
        let header: Value = serde_json::from_slice(&rest[..newline]).unwrap();
        rest = &rest[newline + 1..];
        let length = header["length"].as_u64().unwrap() as usize;
        assert!(rest.len() >= length, "truncated envelope item: {header}");
        let payload = &rest[..length];
        rest = &rest[length..];
        if rest.first() == Some(&b'\n') {
            rest = &rest[1..];
        }
        match header["type"].as_str().unwrap() {
            "event" => {
                event = Some(serde_json::from_slice(payload).unwrap());
            }
            "attachment" => {
                let filename = header["filename"].as_str().unwrap().to_owned();
                assert_eq!(header["content_type"], "application/gzip");
                let mut text = String::new();
                GzDecoder::new(payload).read_to_string(&mut text).unwrap();
                attachments.insert(filename, text);
            }
            other => panic!("unexpected envelope item type: {other}"),
        }
    }
    ParsedEnvelope {
        event: event.expect("envelope has an event"),
        attachments,
    }
}

/// The event in an envelope item's body.
fn event(body: &[u8]) -> Value {
    parse_envelope(body).event
}

fn assert_none_planted(label: &str, text: &str, home: &str, user: &str, host: &str) {
    let lower = text.to_ascii_lowercase();
    for (what, planted) in [
        ("home folder", home),
        ("user name", user),
        ("host name", host),
    ] {
        // The scrubber leaves names of one or two letters alone (`beryl_shell::scrub`).
        if planted.chars().count() >= 3 {
            assert!(
                !lower.contains(&planted.to_ascii_lowercase()),
                "{label} names the {what}: {text}"
            );
        }
    }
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
    let item = telemetry.spool_folder().read(&entries[0]).unwrap();
    let parsed = parse_envelope(&item.body);
    let event = parsed.event;
    assert_none_planted(
        "the spooled crash event",
        &event.to_string(),
        &home,
        &user,
        &host,
    );
    for (name, text) in &parsed.attachments {
        assert_none_planted(name, text, &home, &user, &host);
    }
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

#[test]
fn a_panic_attaches_scrubbed_replay_journal_and_frame_log_tail() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let (home, user, host) = (home(), user(), host());

    let replay_path = data.0.join("replays/20261204-0001.json");
    std::fs::create_dir_all(replay_path.parent().unwrap()).unwrap();
    std::fs::write(
        &replay_path,
        json!({
            "seed": 42,
            "opponent": format!("agent for {user} on {host}"),
            "path": format!("{home}/replays/20261204-0001.json"),
        })
        .to_string(),
    )
    .unwrap();
    telemetry.set_replay(Some(replay_path));

    let frame_log_path = data.0.join("frames.jsonl");
    let frame_lines = [
        json!({ "run": { "checkout": format!("{home}/beryl"), "adapter": format!("{host} GPU") } }),
        json!({ "late": { "at_ms": 10_000.0, "note": "too old" } }),
        json!({ "summary": { "seconds": 60.0, "note": "also too old" } }),
        json!({ "late": { "at_ms": 180_000.0, "note": format!("recent for {user} at {home}") } }),
        json!({ "summary": { "seconds": 210.0, "note": format!("latest on {host}") } }),
    ];
    let frame_text = frame_lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&frame_log_path, frame_text).unwrap();
    telemetry.set_frame_log(Some(frame_log_path));

    let scrubber = Scrubber::for_machine(&data.0);
    let mut facts = Facts::machine();
    facts.set_build(COMMIT, "test");
    let (home_j, user_j, host_j) = (home.clone(), user.clone(), host.clone());
    let _reporter = telemetry
        .report_crashes(CrashReports {
            commit: COMMIT.to_owned(),
            channel: "test".to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent: Arc::new(move || {
                json!([
                    {
                        "message": format!("journal for {user_j} on {host_j}"),
                        "data": { "path": format!("{home_j}/beryl.jsonl") }
                    }
                ])
            }),
        })
        .expect("the stub is a destination");

    panic_on_thread("table", "crash with attachments".to_owned());

    let entries = telemetry.spool_folder().entries();
    assert_eq!(entries.len(), 1, "{entries:?}");
    let item = telemetry.spool_folder().read(&entries[0]).unwrap();
    let parsed = parse_envelope(&item.body);

    let names: Vec<&str> = parsed.attachments.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        vec!["frames.jsonl.gz", "journal.jsonl.gz", "replay.json.gz"]
    );

    assert_none_planted("event", &parsed.event.to_string(), &home, &user, &host);
    for (name, text) in &parsed.attachments {
        assert_none_planted(name, text, &home, &user, &host);
    }

    let frames = &parsed.attachments["frames.jsonl.gz"];
    assert!(frames.contains("\"run\""), "missing run header: {frames}");
    assert!(
        frames.contains("180000"),
        "missing recent late line: {frames}"
    );
    assert!(frames.contains("210"), "missing latest summary: {frames}");
    assert!(
        !frames.contains("too old"),
        "kept lines older than two minutes: {frames}"
    );

    let journal = &parsed.attachments["journal.jsonl.gz"];
    assert!(
        journal.contains("~/beryl.jsonl"),
        "journal not scrubbed: {journal}"
    );

    let replay = &parsed.attachments["replay.json.gz"];
    assert!(
        replay.contains("~/replays/20261204-0001.json"),
        "replay not scrubbed: {replay}"
    );
}

#[test]
fn a_panic_inside_attachment_gathering_does_not_hide_the_original() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);

    let replay_path = data.0.join("replay.json");
    std::fs::write(&replay_path, r#"{"seed":7}"#).unwrap();
    telemetry.set_replay(Some(replay_path));

    let scrubber = Scrubber::for_machine(&data.0);
    let mut facts = Facts::machine();
    facts.set_build(COMMIT, "test");
    let _reporter = telemetry
        .report_crashes(CrashReports {
            commit: COMMIT.to_owned(),
            channel: "test".to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent: Arc::new(|| panic!("boom inside recent")),
        })
        .expect("the stub is a destination");

    panic_on_thread("worker", "original panic".to_owned());

    let entries = telemetry.spool_folder().entries();
    assert_eq!(entries.len(), 1, "{entries:?}");
    let item = telemetry.spool_folder().read(&entries[0]).unwrap();
    let parsed = parse_envelope(&item.body);
    assert_eq!(
        parsed.event["exception"]["values"][0]["value"],
        "original panic"
    );
    assert!(parsed.attachments.contains_key("replay.json.gz"));
}
