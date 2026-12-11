//! Bug report bundling and uploading: active report folders are scrubbed of the player's home
//! folder, user name and host name, zipped as version 2 bundles through `archive::write_one`,
//! posted to `/bug-reports` with their headers regardless of consent, retried on 408/425/429/5xx,
//! and settled with an accepted or rejected receipt so no report is uploaded twice.

use std::fs;
use std::io::{Cursor, Read as _};
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use vellum_shell::Scrubber;
use vellum_telemetry::constants::platform;
use vellum_telemetry::{Consent, Kind, ReceiptStatus, receipts};
use zip::ZipArchive;

use crate::harness::{
    COMMIT, PATIENCE, answer, data_dir, eventually, settle, spooled, start, stub,
};

const PLANTED_HOME: &str = "/Users/player-one";
const PLANTED_USER: &str = "player-one";
const PLANTED_HOST: &str = "workstation-nine";
const SCREENSHOT: &[u8] = b"\x89PNG\r\n\x1a\nfake-screenshot-bytes";

/// Writes a completed report folder `id` under `bugs_root` containing all six scrubbed text files
/// with planted home path, user name and host name, plus a screenshot.
fn write_report(bugs_root: &Path, id: &str) {
    let folder = bugs_root.join(id);
    fs::create_dir_all(&folder).unwrap();
    let files = [
        (
            "report.md",
            format!(
                "# Bug\nJournal: {PLANTED_HOME}/logs/journal.jsonl\nBy {PLANTED_USER} on {PLANTED_HOST}\n"
            ),
        ),
        (
            "journal.jsonl",
            format!(
                r#"{{"path":"{PLANTED_HOME}/replays/g.json","user":"{PLANTED_USER}","host":"{PLANTED_HOST}"}}"#
            ),
        ),
        (
            "tree.txt",
            format!("Root ({PLANTED_HOME}/data) {PLANTED_USER}@{PLANTED_HOST}\n"),
        ),
        (
            "ui.json",
            format!(
                r#"{{"path":"{PLANTED_HOME}/ui","owner":"{PLANTED_USER}","host":"{PLANTED_HOST}"}}"#
            ),
        ),
        (
            "frames.jsonl",
            format!(
                r#"{{"log":"{PLANTED_HOME}/frames","user":"{PLANTED_USER}","host":"{PLANTED_HOST}"}}"#
            ),
        ),
        (
            "table.jsonl",
            format!(
                r#"{{"save":"{PLANTED_HOME}/table","user":"{PLANTED_USER}","host":"{PLANTED_HOST}"}}"#
            ),
        ),
    ];
    for (name, text) in files {
        fs::write(folder.join(name), text).unwrap();
    }
    fs::write(folder.join("screenshot.png"), SCREENSHOT).unwrap();
}

fn planted_scrubber(data: &Path) -> Scrubber {
    Scrubber::new(
        PLANTED_HOME,
        PLANTED_USER,
        PLANTED_HOST,
        &data.to_string_lossy(),
    )
}

#[test]
fn report_is_scrubbed_bundled_and_posted_with_headers() {
    let data = data_dir();
    let bugs = data.0.join("bugs");
    let id = "20260401-120000-test";
    write_report(&bugs, id);
    // Archived and hidden folders must be ignored by `archive::active`.
    write_report(&bugs.join("done"), "20260401-110000-old");
    write_report(&bugs, ".tmp-incomplete");

    let (origin, requests) = stub(vec![answer(201, r#"{"id":"wrk-101"}"#)]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let scrubber = planted_scrubber(&data.0);

    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);

    let request = requests.recv_timeout(PATIENCE).unwrap();
    let install = telemetry.install_id().unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/bug-reports");
    assert_eq!(request.header("content-type"), Some("application/zip"));
    assert_eq!(request.header("x-vellum-commit"), Some(COMMIT));
    assert_eq!(request.header("x-vellum-platform"), Some(platform()));
    assert_eq!(request.header("x-vellum-install"), Some(install.as_str()));

    // Inspect the ZIP: version 2 manifest, scrubbed text files, verbatim screenshot.
    let mut zip = ZipArchive::new(Cursor::new(&request.body)).unwrap();
    let mut manifest_text = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest_text)
        .unwrap();
    let manifest: Value = serde_json::from_str(&manifest_text).unwrap();
    assert_eq!(manifest["format"], "vellum-bug-reports");
    assert_eq!(manifest["version"], 2);
    assert_eq!(manifest["reports"], serde_json::json!([id]));

    for name in [
        "report.md",
        "journal.jsonl",
        "tree.txt",
        "ui.json",
        "frames.jsonl",
        "table.jsonl",
    ] {
        let mut contents = String::new();
        zip.by_name(&format!("reports/{id}/{name}"))
            .unwrap()
            .read_to_string(&mut contents)
            .unwrap();
        let lower = contents.to_ascii_lowercase();
        for (label, planted) in [
            ("home folder", PLANTED_HOME),
            ("user name", PLANTED_USER),
            ("host name", PLANTED_HOST),
        ] {
            assert!(
                !lower.contains(&planted.to_ascii_lowercase()),
                "{name} still contains planted {label}: {contents}"
            );
        }
    }

    let mut screenshot = Vec::new();
    zip.by_name(&format!("reports/{id}/screenshot.png"))
        .unwrap()
        .read_to_end(&mut screenshot)
        .unwrap();
    assert_eq!(screenshot, SCREENSHOT);

    // The original report folder on disk was not modified.
    let original = fs::read_to_string(bugs.join(id).join("report.md")).unwrap();
    assert!(original.contains(PLANTED_HOME));

    eventually("the bundle is removed after 201", || {
        spooled(&telemetry) == 0
    });
    let kept = receipts(&data.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].status, ReceiptStatus::Accepted);
    assert_eq!(kept[0].id, "wrk-101");
    assert_eq!(kept[0].report.as_deref(), Some(id));

    // A report with a receipt is not queued again.
    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 0);
}

#[test]
fn a_development_build_queues_no_report() {
    let data = data_dir();
    let bugs = data.0.join("bugs");
    write_report(&bugs, "20260401-120002-development");
    let (origin, _requests) = stub(vec![]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let scrubber = planted_scrubber(&data.0);

    let development = vellum_telemetry::bugs::DEVELOPMENT_COMMIT;
    assert_eq!(
        telemetry.queue_reports_with(&bugs, development, &scrubber),
        0
    );
    assert_eq!(spooled(&telemetry), 0);
    // The same folder is queued by a build with a real commit, such as the installed app.
    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);
}

#[test]
fn too_many_requests_retries_and_later_created_writes_receipt() {
    let data = data_dir();
    let bugs = data.0.join("bugs");
    let id = "20260401-120001-retry";
    write_report(&bugs, id);

    let (origin, requests) = stub(vec![
        answer(429, ""),
        answer(425, ""),
        answer(201, r#"{"id":"wrk-202"}"#),
    ]);
    let (telemetry, clock) = start(&data.0, Consent::YES, &origin);
    let scrubber = planted_scrubber(&data.0);

    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 1);
    assert_eq!(
        telemetry.status().waits[Kind::Bundle.index()],
        Some(Duration::from_secs(5))
    );
    assert_eq!(spooled(&telemetry), 1);
    assert!(receipts(&data.0).is_empty());

    // Queueing again while waiting in the spool does not create a duplicate item.
    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 0);

    // 425 also retries with doubled backoff (10s).
    clock.advance(Duration::from_secs(5));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 2);
    assert_eq!(
        telemetry.status().waits[Kind::Bundle.index()],
        Some(Duration::from_secs(10))
    );
    assert_eq!(spooled(&telemetry), 1);

    // Subsequent 201 writes the receipt and removes the spooled item.
    clock.advance(Duration::from_secs(10));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 3);
    assert_eq!(spooled(&telemetry), 0);
    let kept = receipts(&data.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].status, ReceiptStatus::Accepted);
    assert_eq!(kept[0].id, "wrk-202");
    assert_eq!(kept[0].report.as_deref(), Some(id));
    assert!(requests.try_recv().is_ok());
}

#[test]
fn not_found_records_rejected_receipt_and_does_not_retry() {
    let data = data_dir();
    let bugs = data.0.join("bugs");
    let id = "20260401-120002-reject";
    write_report(&bugs, id);

    let (origin, _requests) = stub(vec![answer(404, "")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let scrubber = planted_scrubber(&data.0);

    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 1);
    assert_eq!(telemetry.status().waits[Kind::Bundle.index()], None);
    assert_eq!(spooled(&telemetry), 0);

    let receipt_path = data
        .0
        .join("telemetry")
        .join("receipts")
        .join(format!("{id}.json"));
    assert!(receipt_path.is_file());

    let kept = receipts(&data.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].status, ReceiptStatus::Rejected);
    assert_eq!(kept[0].code, Some(404));
    assert_eq!(kept[0].report.as_deref(), Some(id));

    // A rejected report is not queued again.
    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 0);
}

#[test]
fn report_is_sent_with_both_switches_off() {
    let data = data_dir();
    let bugs = data.0.join("bugs");
    let id = "20260401-120003-off";
    write_report(&bugs, id);

    let (origin, requests) = stub(vec![answer(201, r#"{"id":"wrk-303"}"#)]);
    let (telemetry, _clock) = start(&data.0, Consent::NO, &origin);
    let scrubber = planted_scrubber(&data.0);

    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/bug-reports");
    assert_eq!(request.header("content-type"), Some("application/zip"));
    assert_eq!(request.header("x-vellum-commit"), Some(COMMIT));
    assert_eq!(request.header("x-vellum-platform"), Some(platform()));
    assert_eq!(request.header("x-vellum-install"), None);

    eventually("the bundle is removed after 201", || {
        spooled(&telemetry) == 0
    });
    let kept = receipts(&data.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].status, ReceiptStatus::Accepted);
    assert_eq!(kept[0].id, "wrk-303");
}

/// Queues the report `id` in a fresh `bugs` folder under `data`.
fn queue(telemetry: &vellum_telemetry::Telemetry, data: &Path, id: &str) {
    let bugs = data.join("bugs");
    write_report(&bugs, id);
    let scrubber = planted_scrubber(data);
    assert_eq!(telemetry.queue_reports_with(&bugs, COMMIT, &scrubber), 1);
}

#[test]
fn a_report_waits_through_every_retryable_answer_up_to_an_hour_and_is_then_accepted() {
    let data = data_dir();
    let id = "20260401-120004-cap";
    // 408, 425 and 429 retry like a 5xx; the wait then doubles from five seconds to an hour.
    let mut answers = vec![answer(408, ""), answer(425, ""), answer(429, "")];
    answers.extend((0..9).map(|_| answer(503, "")));
    answers.push(answer(201, r#"{"id":"wrk-404"}"#));
    let (origin, requests) = stub(answers);
    let (telemetry, clock) = start(&data.0, Consent::NO, &origin);
    queue(&telemetry, &data.0, id);

    let mut total = Duration::ZERO;
    let waits = [5, 10, 20, 40, 80, 160, 320, 640, 1280, 2560, 3600, 3600];
    for (attempt, seconds) in waits.into_iter().enumerate() {
        settle(&telemetry);
        assert_eq!(telemetry.status().attempts, attempt as u64 + 1);
        let wait = Duration::from_secs(seconds);
        assert_eq!(telemetry.status().waits[Kind::Bundle.index()], Some(wait));
        // Retryable answers keep the report waiting and record nothing.
        assert!(receipts(&data.0).is_empty());
        assert_eq!(spooled(&telemetry), 1);
        // One second short of the wait sends nothing.
        clock.advance(Duration::from_secs(seconds - 1));
        settle(&telemetry);
        assert_eq!(telemetry.status().attempts, attempt as u64 + 1);
        clock.advance(Duration::from_secs(1));
        total += wait;
    }
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 13);
    assert_eq!(requests.try_iter().count(), 13);
    assert_eq!(spooled(&telemetry), 0);

    let kept = receipts(&data.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].status, ReceiptStatus::Accepted);
    assert_eq!(kept[0].id, "wrk-404");
    // The receipt is stamped with the moment of the accepting answer.
    let start_ms = 1_767_225_600_000;
    assert_eq!(
        kept[0].accepted_unix_ms,
        start_ms + u64::try_from(total.as_millis()).unwrap()
    );
}

#[test]
fn a_report_is_recorded_as_rejected_only_when_the_refusal_is_final() {
    let data = data_dir();
    let id = "20260401-120005-final";
    let (origin, _requests) = stub(vec![answer(408, ""), answer(429, ""), answer(403, "")]);
    let (telemetry, clock) = start(&data.0, Consent::NO, &origin);
    queue(&telemetry, &data.0, id);

    settle(&telemetry);
    clock.advance(Duration::from_secs(5));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 2);
    assert!(
        receipts(&data.0).is_empty(),
        "a retryable answer is not final"
    );

    clock.advance(Duration::from_secs(10));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 3);
    let kept = receipts(&data.0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].status, ReceiptStatus::Rejected);
    assert_eq!(kept[0].code, Some(403));
    assert_eq!(spooled(&telemetry), 0);
}
