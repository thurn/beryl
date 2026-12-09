//! The install id exists only while a switch is on: the first yes makes it, it stays the same
//! while a switch stays on, both switches off delete it with the spool's governed items, and a
//! later yes makes a new one.

use serde_json::json;
use vellum_telemetry::{Consent, Headers, InstallId, Kind, identity, receipts};

use crate::harness::{COMMIT, answer, data_dir, eventually, settle, spooled, start, stub};

fn bundle() -> Headers {
    [("commit", COMMIT), ("report", "report-1")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

#[test]
fn the_first_yes_makes_an_id_that_later_calls_keep() {
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    assert_eq!(telemetry.install_id(), None);
    assert!(!identity::path(&data.0).exists());

    telemetry.set_consent(Consent::YES);
    let text = std::fs::read_to_string(identity::path(&data.0)).unwrap();
    assert_eq!(text.len(), 32);
    assert!(
        text.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "{text}"
    );
    let id = telemetry.install_id().unwrap();
    assert_eq!(id.as_str(), text);

    telemetry.set_consent(Consent {
        gameplay_logs: false,
        ..Consent::YES
    });
    assert_eq!(telemetry.install_id(), Some(id.clone()));
    assert_eq!(InstallId::load_or_create(&data.0).unwrap(), id);
}

#[test]
fn both_switches_off_delete_the_id_and_spool_but_keep_bug_reports_and_a_later_yes_makes_a_new_id() {
    let data = data_dir();
    // One bug report is accepted; after that the stub stops listening, so everything else waits.
    let (origin, _requests) = stub(vec![answer(201, "{\"id\":\"r-1\"}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    let first = telemetry.install_id().unwrap();
    assert!(telemetry.spool(Kind::Bundle, bundle(), Vec::new()));
    eventually("the receipt is kept", || receipts(&data.0).len() == 1);
    eventually("the bug report is sent", || spooled(&telemetry) == 0);

    assert!(telemetry.spool(Kind::Envelope, Headers::new(), b"e".to_vec()));
    assert!(telemetry.spool(Kind::Bundle, bundle(), Vec::new()));
    telemetry.record_analytics(json!({ "event": "e", "distinct_id": first.as_str() }));
    settle(&telemetry);
    assert_eq!(spooled(&telemetry), 3);

    telemetry.set_consent(Consent::NO);
    assert_eq!(telemetry.install_id(), None);
    assert!(!identity::path(&data.0).exists());
    let left: Vec<Kind> = telemetry
        .spool_folder()
        .entries()
        .iter()
        .map(|e| e.kind)
        .collect();
    assert_eq!(left, [Kind::Bundle]);
    assert_eq!(receipts(&data.0).len(), 1);

    telemetry.set_consent(Consent {
        crash_reports: false,
        ..Consent::YES
    });
    let second = telemetry.install_id().unwrap();
    assert_ne!(second, first);
    assert!(identity::path(&data.0).exists());
}
