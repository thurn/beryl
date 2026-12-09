//! A finished game's replay file: gzipped and put to the Worker under the install id and the
//! file's name while gameplay logs are on, and neither read nor spooled while they are off.

use std::io::Read as _;

use flate2::read::GzDecoder;
use vellum_telemetry::Consent;

use crate::harness::{PATIENCE, answer, data_dir, settle, spooled, start, stub};

/// A replay's text, which the test only needs to get back unchanged.
const REPLAY: &str = r#"{"seed":7,"decks":[[],[]],"log":[]}"#;

#[test]
fn a_finished_game_is_put_gzipped_under_its_install_and_game() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(204, "")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let file = data.0.join("1700000000.123456789-3.json");
    std::fs::write(&file, REPLAY).unwrap();
    assert!(telemetry.replays().upload(&file));
    let request = requests.recv_timeout(PATIENCE).unwrap();
    let install = telemetry.install_id().unwrap();
    assert_eq!(request.method, "PUT");
    assert_eq!(
        request.path,
        format!("/replays/{}/1700000000.123456789-3", install.as_str())
    );
    assert_eq!(request.header("content-type"), Some("application/gzip"));
    assert_eq!(request.body[..2], [0x1f, 0x8b], "the gzip magic bytes");
    let mut text = String::new();
    GzDecoder::new(&request.body[..])
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, REPLAY);
}

#[test]
fn with_gameplay_logs_off_no_replay_is_spooled() {
    let crash_reports_only = Consent {
        gameplay_logs: false,
        ..Consent::YES
    };
    for consent in [Consent::NO, Consent::default(), crash_reports_only] {
        let data = data_dir();
        let (origin, requests) = stub(vec![answer(204, "")]);
        let (telemetry, _clock) = start(&data.0, consent, &origin);
        let file = data.0.join("1700000000-3.json");
        std::fs::write(&file, REPLAY).unwrap();
        assert!(!telemetry.replays().upload(&file));
        settle(&telemetry);
        assert_eq!(spooled(&telemetry), 0);
        assert!(requests.try_recv().is_err());
    }
}
