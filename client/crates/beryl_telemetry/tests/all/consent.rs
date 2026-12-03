//! Consent: nothing for gameplay logs is written while they are off, and crash reports wait for
//! the prompt's answer, which sends or deletes them.

use beryl_telemetry::{Consent, Headers, Kind};
use serde_json::json;

use crate::harness::{
    INSTALL, PATIENCE, answer, data_dir, eventually, settle, spooled, start, stub,
};

#[test]
fn with_both_switches_off_no_analytics_or_replay_is_written() {
    for consent in [Consent::NO, Consent::default()] {
        let data = data_dir();
        let (origin, requests) = stub(vec![answer(200, "{}")]);
        let (telemetry, _clock) = start(&data.0, consent, &origin);
        telemetry.record_analytics(json!({ "event": "e", "distinct_id": "d" }));
        let ids: Headers = [("install", INSTALL), ("game", "g")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        assert!(!telemetry.spool(Kind::Replay, ids, vec![1]));
        assert!(!telemetry.spool(Kind::Analytics, Headers::new(), b"[]".to_vec()));
        settle(&telemetry);
        assert_eq!(spooled(&telemetry), 0);
        assert!(requests.try_recv().is_err());
    }
}

#[test]
fn a_crash_report_is_held_until_a_yes_sends_it() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    assert!(telemetry.spool(Kind::Envelope, Headers::new(), b"e".to_vec()));
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 1);
    assert!(
        requests.try_recv().is_err(),
        "sent before the prompt was answered"
    );

    telemetry.set_consent(Consent::YES);
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.path, "/api/1/envelope/");
    eventually("the crash report is deleted", || spooled(&telemetry) == 0);
}

#[test]
fn a_no_deletes_held_crash_reports() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    telemetry.spool(Kind::Envelope, Headers::new(), b"e".to_vec());
    telemetry.spool(Kind::Minidump, Headers::new(), b"m".to_vec());
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 2);
    telemetry.set_consent(Consent::NO);
    assert_eq!(spooled(&telemetry), 0);
    assert!(!telemetry.spool(Kind::Envelope, Headers::new(), b"e".to_vec()));
    settle(&telemetry);
    assert!(requests.try_recv().is_err());
}

#[test]
fn turning_gameplay_logs_off_deletes_waiting_analytics_but_keeps_crash_reports() {
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    // No server answers, so both stay in the spool waiting to be tried again.
    telemetry.spool(Kind::Envelope, Headers::new(), b"e".to_vec());
    telemetry.record_analytics(json!({ "event": "e", "distinct_id": "d" }));
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 2);
    telemetry.set_consent(Consent {
        gameplay_logs: false,
        ..Consent::YES
    });
    let left: Vec<Kind> = telemetry
        .spool_folder()
        .entries()
        .iter()
        .map(|e| e.kind)
        .collect();
    assert_eq!(left, [Kind::Envelope]);
}
