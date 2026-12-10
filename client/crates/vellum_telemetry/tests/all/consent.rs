//! Consent: nothing for gameplay logs is written while they are off, and crash reports wait for
//! the prompt's answer, which sends or deletes them.

use serde_json::json;
use vellum_telemetry::{Consent, Event, Headers, Kind};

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
    assert!(telemetry.spool(Kind::Envelope, Headers::new(), b"e".to_vec()));
    // A minidump already on disk must be removed on No, even on builds that cannot capture one.
    telemetry
        .spool_folder()
        .write(Kind::Minidump, 0, &Headers::new(), b"m")
        .unwrap();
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

#[test]
fn analytics_keeps_only_the_first_match_start_while_the_answer_is_pending() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let match_started = |id: &str| Event::MatchStarted {
        decks: vec!["forgetful-fish".to_owned()],
        effort: "custom".to_owned(),
        game: Some(id.to_owned()),
    };
    telemetry.record(&match_started("first"));
    for _ in 0..100 {
        telemetry.record(&match_started("another"));
    }
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 0);
    assert!(requests.try_recv().is_err());

    telemetry.set_consent(Consent::YES);
    telemetry.record(&match_started("with-consent"));
    settle(&telemetry);
    let batch = requests.recv_timeout(PATIENCE).unwrap().json();
    let ids: Vec<_> = batch["batch"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["properties"]["game"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["first", "with-consent"]);
}

#[test]
fn analytics_discarded_on_no_stays_discarded_if_the_player_enables_logs_later() {
    let data = data_dir();
    let (origin, _) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    telemetry.record(&Event::AppStarted {
        first_frame_ms: 17,
        launch_wait_ms: None,
        host_ms: None,
        last_run_clean: true,
    });
    telemetry.set_consent(Consent::NO);
    telemetry.set_consent(Consent::YES);
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 0);
}
