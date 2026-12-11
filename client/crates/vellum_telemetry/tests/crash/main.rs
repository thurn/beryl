//! Crash reports from Rust panics, in their own test binary because the panic hook is
//! process-wide: a panic on a thread writes one envelope to the spool, scrubbed of this
//! machine's real home folder, user name and host name; it is held until the Analytics prompt is
//! answered, sent after a yes and deleted after a no; and a sixth crash on one day is dropped.
//! A call into the library that does not return is reported as a freeze (`hang`). A panic event
//! lists the loaded binaries that symbolicate it (`images`).

// The shared stub server and data folders; this binary uses only part of them.
mod hang;
#[path = "../all/harness.rs"]
#[allow(dead_code)]
mod harness;
mod images;

use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use flate2::read::GzDecoder;
use sentry::protocol::Frame;
use serde_json::{Value, json};
use vellum_shell::Scrubber;
use vellum_telemetry::crash::Recent;
use vellum_telemetry::facts::Facts;
use vellum_telemetry::{Consent, CrashReports, Event, Kind, Reporter, Telemetry};
use zip::ZipArchive;

use crate::harness::{
    COMMIT, PATIENCE, answer, data_dir, eventually, settle, spooled, start, stub,
};

/// Tests here take turns, since every reporter shares the process's panic hook.
static TURN: Mutex<()> = Mutex::new(());

/// Reports `telemetry`'s crashes with this machine's scrubber, a journal of one record that
/// names the home folder, and the facts of a build of [`COMMIT`].
fn report(telemetry: &Telemetry, data: &Path) -> Reporter {
    let path = format!("{}/journal.jsonl", home());
    report_with_journal(
        telemetry,
        Scrubber::for_machine(data),
        Arc::new(move || json!([{ "message": "opened the journal", "data": { "path": path } }])),
    )
}

fn report_with_journal(telemetry: &Telemetry, scrubber: Scrubber, recent: Recent) -> Reporter {
    let mut facts = Facts::machine();
    facts.set_build(COMMIT, "test");
    telemetry
        .report_crashes(CrashReports {
            commit: COMMIT.to_owned(),
            channel: "test".to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent,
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
        // The scrubber leaves names of one or two letters alone (`vellum_shell::scrub`).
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
        json!({ "run": { "checkout": format!("{home}/vellum"), "adapter": format!("{host} GPU") } }),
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
                        "data": { "path": format!("{home_j}/vellum.jsonl") }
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
        journal.contains("~/vellum.jsonl"),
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

/// This machine's real home folder, user name and host name, planted in every outbound path by
/// [`every_outbound_path_scrubs_planted_values`].
struct Planted {
    home: String,
    user: String,
    /// The host name up to its first dot, which is what a slug or a file name would carry.
    host: String,
    /// The full host name as the operating system prints it.
    full_host: String,
}

impl Planted {
    fn machine() -> Self {
        let full_host = host();
        let host = full_host.split('.').next().unwrap_or(&full_host).to_owned();
        Self {
            home: home(),
            user: user(),
            host,
            full_host,
        }
    }

    /// Asserts that `text`, found at `label`, names none of the planted values.
    fn assert_absent(&self, label: &str, text: &str) {
        assert_none_planted(label, text, &self.home, &self.user, &self.host);
    }

    /// A sentence that names all three planted values, with `path` under the home folder.
    fn sentence(&self, path: &str) -> String {
        format!(
            "{}/{path} for {} on {}",
            self.home, self.user, self.full_host
        )
    }
}

/// Writes a replay whose live, dotted file stem carries the planted user and host names, and
/// returns its path and stem.
fn plant_replay(data: &Path, planted: &Planted) -> (std::path::PathBuf, String) {
    let stem = format!("1700000000.123456789-{}-{}", planted.user, planted.host);
    let path = data.join("replays").join(format!("{stem}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, r#"{"seed":7,"decks":[[],[]],"log":[]}"#).unwrap();
    (path, stem)
}

/// Reports `telemetry`'s crashes with planted values in the frame log and the journal record,
/// attaches `replay`, and panics with a message that names all three.
fn plant_crash(telemetry: &Telemetry, data: &Path, replay: &Path, planted: &Planted) -> Reporter {
    let frame_log = data.join("frames.jsonl");
    let line = json!({ "run": { "note": planted.sentence("frames.jsonl") } });
    std::fs::write(&frame_log, format!("{line}\n")).unwrap();
    telemetry.set_frame_log(Some(frame_log));
    telemetry.set_replay(Some(replay.to_owned()));
    let scrubber = Scrubber::for_machine(data);
    let mut facts = Facts::machine();
    facts.set_build(COMMIT, "test");
    let journal = planted.sentence("journal.jsonl");
    let reporter = telemetry
        .report_crashes(CrashReports {
            commit: COMMIT.to_owned(),
            channel: "test".to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent: Arc::new(move || json!([{ "message": journal.clone() }])),
        })
        .expect("the stub is a destination");
    panic_on_thread(
        "pipeline-panic",
        format!("crash at {}", planted.sentence("src/lib.rs")),
    );
    reporter
}

/// Records two analytics events whose hardware strings and game carry planted values.
fn plant_events(telemetry: &Telemetry, game: &str, planted: &Planted) {
    let (host, user) = (planted.full_host.clone(), planted.user.clone());
    telemetry.update_facts(|facts| {
        facts.set_build(COMMIT, "test");
        facts.cpu_brand = Some(format!("CPU on {host}"));
        facts.adapter_name = Some(format!("GPU for {user}"));
    });
    telemetry.record(&Event::MatchStarted {
        decks: vec![
            "legacy-jeskai-control".to_owned(),
            "legacy-jeskai-control".to_owned(),
        ],
        effort: "5".to_owned(),
        game: Some(game.to_owned()),
    });
    telemetry.record(&Event::GameFinished {
        result: "win".to_owned(),
        turns: 6,
        duration_s: 42.0,
        frame_ms: None,
        late_frames: None,
        decision_thinking_ms: None,
        decision_wall_ms: None,
        peak_memory_mb: None,
        errors: BTreeMap::new(),
        game: Some(game.to_owned()),
    });
}

/// Writes one bug report whose folder id ends with a slug of the planted names and whose every
/// text file names all three, and returns the reports folder.
fn plant_bug_report(data: &Path, planted: &Planted) -> std::path::PathBuf {
    let bugs = data.join("bugs");
    let slug = |text: &str| {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
            .join("-")
    };
    let id = format!(
        "20261204-120000-abcdef01-{}-{}",
        slug(&planted.user),
        slug(&planted.host)
    );
    let folder = bugs.join(id);
    std::fs::create_dir_all(&folder).unwrap();
    let files = [
        (
            "report.md",
            format!(
                "# Bug\n\nSaw a crash at {}\n",
                planted.sentence("Desktop/save.json")
            ),
        ),
        (
            "journal.jsonl",
            format!("{}\n", json!({ "msg": planted.sentence("journal.jsonl") })),
        ),
        ("tree.txt", format!("root {}\n", planted.sentence("tree"))),
        (
            "ui.json",
            json!({ "note": planted.sentence("ui") }).to_string(),
        ),
    ];
    for (name, text) in files {
        std::fs::write(folder.join(name), text).unwrap();
    }
    bugs
}

/// Checks all the ZIP entry names and contents, and returns the decoded files.
fn scrubbed_zip(body: &[u8], planted: &Planted) -> BTreeMap<String, String> {
    let mut zip = ZipArchive::new(Cursor::new(body)).unwrap();
    let mut files = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().to_owned();
        planted.assert_absent("zip entry name", &name);
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        planted.assert_absent(&format!("zip entry {name}"), &text);
        assert!(files.insert(name, text).is_none(), "duplicate ZIP entry");
    }
    files
}

#[test]
fn the_spool_keeps_scrubbed_stack_frames_journal_and_report() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let planted = Planted {
        home: "/home/crash-fixture".to_owned(),
        user: "fixture-person".to_owned(),
        host: "fixture-machine".to_owned(),
        full_host: "fixture-machine.local".to_owned(),
    };
    let scrubber = Scrubber::new(&planted.home, &planted.user, &planted.full_host, "");
    // The unanswered prompt holds the crash. A retryable response holds the bug report.
    let (origin, _requests) = stub(vec![answer(503, "")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let journal = json!({ "message": planted.sentence("journal.jsonl") });
    let _reporter = report_with_journal(
        &telemetry,
        scrubber.clone(),
        Arc::new(move || json!([journal.clone()])),
    );

    // Add a frame to the panic event before the transport serializes it. The planted path is
    // independent of this checkout and of the symbols available in the test binary.
    let frame = Frame {
        abs_path: Some(format!(
            "{}/{}/{}/src/table.rs",
            planted.home, planted.full_host, planted.user
        )),
        filename: Some("table.rs".to_owned()),
        ..Frame::default()
    };
    let joined = std::thread::spawn(move || {
        sentry::configure_scope(|scope| {
            scope.add_event_processor(move |mut event| {
                if let Some(exception) = event.exception.values.first_mut() {
                    exception
                        .stacktrace
                        .get_or_insert_default()
                        .frames
                        .push(frame.clone());
                }
                Some(event)
            });
        });
        panic!("table stopped");
    })
    .join();
    assert!(joined.is_err());

    let bugs = data.0.join("bugs");
    let folder = bugs.join("table-crash");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("report.md"),
        format!(
            "# Table crash\n\nOpened {}.\n",
            planted.sentence("save.json")
        ),
    )
    .unwrap();
    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);
    settle(&telemetry);

    let spool = telemetry.spool_folder();
    let entries = spool.entries();
    assert_eq!(entries.len(), 2, "{entries:?}");
    let read_body = |kind| {
        let entry = entries.iter().find(|entry| entry.kind == kind).unwrap();
        let item = spool.read(entry).unwrap();
        for (name, value) in &item.headers {
            planted.assert_absent("spool header name", name);
            planted.assert_absent(name, value);
        }
        item.body
    };

    let envelope = parse_envelope(&read_body(Kind::Envelope));
    planted.assert_absent("spooled event", &envelope.event.to_string());
    for (name, text) in &envelope.attachments {
        planted.assert_absent("envelope attachment name", name);
        planted.assert_absent(name, text);
    }
    let frames = envelope.event["exception"]["values"][0]["stacktrace"]["frames"]
        .as_array()
        .unwrap();
    assert!(
        frames.iter().any(|frame| {
            frame["filename"] == "table.rs" && frame["abs_path"] == "~/HOST/USER/src/table.rs"
        }),
        "the scrubbed table.rs frame is missing"
    );
    let journal = json!({ "message": "~/journal.jsonl for USER on HOST" });
    assert_eq!(envelope.event["extra"]["journal"], json!([journal]));
    assert_eq!(
        serde_json::from_str::<Value>(&envelope.attachments["journal.jsonl.gz"]).unwrap(),
        journal
    );

    let files = scrubbed_zip(&read_body(Kind::Bundle), &planted);
    assert_eq!(
        files["reports/table-crash/report.md"],
        "# Table crash\n\nOpened ~/save.json for USER on HOST.\n"
    );
}

/// Decodes each request's body (batch JSON, envelope items, gzip, ZIP entries) and checks the
/// decoded text too, since compression would hide a planted value from the raw-byte check.
fn assert_decoded_absent(seen: &BTreeMap<&str, harness::Request>, planted: &Planted) {
    let analytics = seen["analytics"].json();
    let batch = analytics["batch"].as_array().unwrap();
    assert_eq!(batch.len(), 2);
    for event in batch {
        assert_eq!(event["properties"]["$ip"], Value::Null);
        assert_eq!(event["properties"]["$geoip_disable"], Value::Bool(true));
        planted.assert_absent("analytics event", &event.to_string());
    }
    let envelope = parse_envelope(&seen["envelope"].body);
    planted.assert_absent("envelope event", &envelope.event.to_string());
    for (name, text) in &envelope.attachments {
        planted.assert_absent(&format!("envelope attachment {name}"), text);
    }
    let mut replay = String::new();
    GzDecoder::new(&seen["replay"].body[..])
        .read_to_string(&mut replay)
        .unwrap();
    planted.assert_absent("replay body", &replay);
    let files = scrubbed_zip(&seen["bug-report"].body, planted);
    assert!(
        files.len() >= 5,
        "expected manifest + scrubbed files in zip"
    );
}

#[test]
fn every_outbound_path_scrubs_planted_values() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let planted = Planted::machine();
    let (origin, requests) = stub(vec![
        answer(200, "{}"),
        answer(200, "{}"),
        answer(204, ""),
        answer(201, "{\"id\":\"r-1\"}"),
    ]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let (replay, game) = plant_replay(&data.0, &planted);
    let _reporter = plant_crash(&telemetry, &data.0, &replay, &planted);
    plant_events(&telemetry, &game, &planted);
    assert!(telemetry.replays().upload(&replay));
    let bugs = plant_bug_report(&data.0, &planted);
    assert_eq!(telemetry.queue_reports(&bugs, COMMIT), 1);
    telemetry.flush(Duration::from_secs(5));

    let mut seen = BTreeMap::new();
    for _ in 0..4 {
        let request = requests.recv_timeout(PATIENCE).unwrap();
        let kind = match request.path.as_str() {
            "/api/1/envelope/" => "envelope",
            "/batch/" => "analytics",
            "/bug-reports" => "bug-report",
            path if path.starts_with("/replays/") => "replay",
            path => panic!("unexpected request path: {path}"),
        };
        planted.assert_absent(&format!("{kind} path"), &request.path);
        for (name, value) in &request.headers {
            planted.assert_absent(&format!("{kind} header {name}"), value);
        }
        planted.assert_absent(
            &format!("{kind} raw body"),
            &String::from_utf8_lossy(&request.body),
        );
        seen.insert(kind, request);
    }
    assert_eq!(
        seen.keys().copied().collect::<Vec<_>>(),
        vec!["analytics", "bug-report", "envelope", "replay"]
    );
    assert!(
        seen["replay"].path.contains("1700000000.123456789-"),
        "expected the dotted replay stem in the path: {}",
        seen["replay"].path
    );
    assert_decoded_absent(&seen, &planted);
}
