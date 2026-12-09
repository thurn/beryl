//! The request each kind of item is sent as: a Sentry envelope to the DSN's envelope endpoint,
//! a replay put to the Worker, and a bug report posted to the Worker with its build, platform
//! and install, ignoring consent.

use std::time::{Duration, Instant};

use vellum_telemetry::constants::platform;
use vellum_telemetry::{Consent, Headers, Kind, receipts};

use crate::harness::{
    COMMIT, INSTALL, PATIENCE, answer, data_dir, eventually, hang, settle, spooled, start, stub,
};

fn headers(pairs: &[(&str, &str)]) -> Headers {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[test]
fn an_envelope_posts_to_the_dsn_endpoint_with_its_key() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    assert!(telemetry.spool(
        Kind::Envelope,
        Headers::new(),
        b"{}\n{\"type\":\"event\"}\n".to_vec()
    ));
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/api/1/envelope/");
    assert_eq!(
        request.header("content-type"),
        Some("application/x-sentry-envelope")
    );
    let auth = request.header("x-sentry-auth").unwrap();
    assert!(
        auth.starts_with("Sentry sentry_version=7, sentry_key=key,"),
        "{auth}"
    );
    assert_eq!(request.body, b"{}\n{\"type\":\"event\"}\n");
    eventually("the envelope is deleted", || spooled(&telemetry) == 0);
}

#[test]
fn a_replay_is_put_under_its_install_and_game() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(204, "")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let ids = headers(&[("install", INSTALL), ("game", "g-1")]);
    assert!(telemetry.spool(Kind::Replay, ids, vec![0x1f, 0x8b, 8]));
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(request.path, format!("/replays/{INSTALL}/g-1"));
    assert_eq!(request.header("content-type"), Some("application/gzip"));
    assert_eq!(request.body, [0x1f, 0x8b, 8]);
    eventually("the replay is deleted", || spooled(&telemetry) == 0);
}

#[test]
fn a_bug_report_is_sent_with_both_switches_off_and_keeps_a_receipt() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(201, "{\"id\":\"r-42\"}")]);
    let (telemetry, _clock) = start(&data.0, Consent::NO, &origin);
    let names = headers(&[
        ("commit", COMMIT),
        ("install", INSTALL),
        ("report", "report-7"),
    ]);
    assert!(telemetry.spool(Kind::Bundle, names, b"PK\x03\x04".to_vec()));
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/bug-reports");
    assert_eq!(request.header("content-type"), Some("application/zip"));
    assert_eq!(request.header("x-vellum-commit"), Some(COMMIT));
    assert_eq!(request.header("x-vellum-platform"), Some(platform()));
    assert_eq!(request.header("x-vellum-install"), Some(INSTALL));
    assert_eq!(request.body, b"PK\x03\x04");
    eventually("the bug report is deleted", || spooled(&telemetry) == 0);
    let receipts = receipts(&data.0);
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].id, "r-42");
    assert_eq!(receipts[0].report.as_deref(), Some("report-7"));
}

#[test]
fn a_bug_report_without_an_install_id_names_none() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(201, "{\"id\":\"r-1\"}")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    assert!(telemetry.spool(Kind::Bundle, headers(&[("commit", COMMIT)]), Vec::new()));
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.header("x-vellum-install"), None);
}

#[test]
fn a_consent_change_keeps_a_waiting_bug_report() {
    let data = data_dir();
    let (origin, _requests) = stub(vec![answer(503, "")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    telemetry.spool(Kind::Bundle, headers(&[("commit", COMMIT)]), Vec::new());
    settle(&telemetry);
    telemetry.set_consent(Consent::NO);
    assert_eq!(spooled(&telemetry), 1);
}

#[test]
fn a_flush_returns_within_its_wait_while_a_send_hangs() {
    let data = data_dir();
    let (origin, requests) = stub(vec![hang()]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    telemetry.spool(Kind::Bundle, headers(&[("commit", COMMIT)]), Vec::new());
    requests.recv_timeout(PATIENCE).unwrap();
    let begun = Instant::now();
    telemetry.flush(Duration::ZERO);
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "{:?}",
        begun.elapsed()
    );
    let begun = Instant::now();
    telemetry.flush(Duration::from_millis(100));
    assert!(
        begun.elapsed() < Duration::from_secs(2),
        "{:?}",
        begun.elapsed()
    );
}
