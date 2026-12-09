//! What the uploader does with each answer: a 2xx deletes the item, a 5xx or 429 keeps it and
//! waits (doubling from five seconds, or as long as `Retry-After` says), and any other 4xx
//! deletes it and journals the status.

use std::time::Duration;

use std::sync::{Arc, Mutex};

use serde_json::json;
use vellum_telemetry::{Consent, Kind, Level, Options, Telemetry};

use crate::harness::{answer, data_dir, settle, spooled, start, stub, urls};

fn one_event(telemetry: &Telemetry) {
    telemetry.record_analytics(json!({ "event": "e", "distinct_id": "d" }));
    settle(telemetry);
}

fn wait(telemetry: &Telemetry) -> Option<Duration> {
    telemetry.status().waits[Kind::Analytics.index()]
}

#[test]
fn a_server_error_keeps_the_item_and_doubles_the_wait() {
    let data = data_dir();
    let (origin, _requests) = stub(vec![answer(500, ""), answer(503, ""), answer(200, "{}")]);
    let (telemetry, clock) = start(&data.0, Consent::YES, &origin);
    one_event(&telemetry);
    assert_eq!(telemetry.status().attempts, 1);
    assert_eq!(wait(&telemetry), Some(Duration::from_secs(5)));
    assert_eq!(spooled(&telemetry), 1);

    clock.advance(Duration::from_secs(4));
    settle(&telemetry);
    assert_eq!(
        telemetry.status().attempts,
        1,
        "tried again before the wait ran out"
    );

    clock.advance(Duration::from_secs(1));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 2);
    assert_eq!(wait(&telemetry), Some(Duration::from_secs(10)));
    assert_eq!(spooled(&telemetry), 1);

    clock.advance(Duration::from_secs(10));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 3);
    assert_eq!(wait(&telemetry), None);
    assert_eq!(spooled(&telemetry), 0);
}

#[test]
fn too_many_requests_waits_as_long_as_retry_after_says() {
    let data = data_dir();
    let (origin, _requests) = stub(vec![
        answer(429, "").with("Retry-After", "9"),
        answer(200, "{}"),
    ]);
    let (telemetry, clock) = start(&data.0, Consent::YES, &origin);
    one_event(&telemetry);
    assert_eq!(wait(&telemetry), Some(Duration::from_secs(9)));

    clock.advance(Duration::from_secs(8));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 1);

    clock.advance(Duration::from_secs(1));
    settle(&telemetry);
    assert_eq!(telemetry.status().attempts, 2);
    assert_eq!(spooled(&telemetry), 0);
}

#[test]
fn a_refusal_deletes_the_item_and_journals_its_status() {
    let data = data_dir();
    let (origin, _requests) = stub(vec![answer(404, "")]);
    let records = Arc::new(Mutex::new(Vec::new()));
    let journal = Arc::clone(&records);
    let options = Options {
        journal: Arc::new(move |level, _: &str, data| journal.lock().unwrap().push((level, data))),
        ..Options::default()
    };
    let telemetry = Telemetry::start_with(data.0.clone(), Consent::YES, urls(&origin), options);
    one_event(&telemetry);
    assert_eq!(telemetry.status().attempts, 1);
    assert_eq!(spooled(&telemetry), 0);
    assert_eq!(wait(&telemetry), None);
    let warning = (Level::Warn, json!({ "kind": "analytics", "status": 404 }));
    assert!(
        records.lock().unwrap().contains(&warning),
        "no warning names the kind and the status"
    );
}

#[test]
fn a_network_error_keeps_the_item() {
    let data = data_dir();
    // No answers: the stub stops listening at once, so the connection is refused.
    let (origin, _requests) = stub(Vec::new());
    std::thread::sleep(Duration::from_millis(20));
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    one_event(&telemetry);
    assert_eq!(telemetry.status().attempts, 1);
    assert_eq!(wait(&telemetry), Some(Duration::from_secs(5)));
    assert_eq!(spooled(&telemetry), 1);
}
