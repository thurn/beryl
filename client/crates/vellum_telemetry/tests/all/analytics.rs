//! Analytics events: batched in memory, then posted to `PostHog`'s `/batch/` endpoint marked so
//! that `PostHog` stores no IP address.

use std::time::Duration;

use serde_json::json;
use vellum_telemetry::Consent;

use crate::harness::{PATIENCE, answer, data_dir, eventually, settle, spooled, start, stub};

#[test]
fn a_flushed_batch_posts_the_posthog_body() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{\"status\":1}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    telemetry.record_analytics(json!({
        "event": "match_started",
        "distinct_id": "d1",
        "properties": { "deck": "legacy-jeskai-control" },
    }));
    telemetry.record_analytics(json!({ "event": "match_ended", "distinct_id": "d1" }));
    settle(&telemetry);

    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/batch/");
    assert_eq!(request.header("content-type"), Some("application/json"));
    assert_eq!(
        request.json(),
        json!({
            "api_key": "phc_test",
            "batch": [
                {
                    "event": "match_started",
                    "distinct_id": "d1",
                    "properties": { "deck": "legacy-jeskai-control", "$ip": null, "$geoip_disable": true },
                },
                {
                    "event": "match_ended",
                    "distinct_id": "d1",
                    "properties": { "$ip": null, "$geoip_disable": true },
                },
            ],
        })
    );
    eventually("the sent batch is deleted", || spooled(&telemetry) == 0);
}

#[test]
fn fifty_events_are_sent_without_a_flush() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    for n in 0..50 {
        telemetry.record_analytics(
            json!({ "event": "e", "distinct_id": "d", "properties": { "n": n } }),
        );
    }
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.json()["batch"].as_array().unwrap().len(), 50);
}

#[test]
fn a_batch_is_sent_thirty_seconds_after_its_first_event() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, clock) = start(&data.0, Consent::YES, &origin);
    telemetry.record_analytics(json!({ "event": "e", "distinct_id": "d" }));
    clock.advance(Duration::from_secs(29));
    assert!(requests.recv_timeout(Duration::from_millis(50)).is_err());
    clock.advance(Duration::from_secs(1));
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.json()["batch"].as_array().unwrap().len(), 1);
}
