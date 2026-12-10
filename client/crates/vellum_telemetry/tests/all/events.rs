//! `Telemetry::record`: each event is posted with the common properties, the install id as its
//! `distinct_id` and no IP address, nothing is sent with both switches off, and after the first
//! hour of matches only the events that are always sent pass.

use std::time::Duration;

use serde_json::Value;
use vellum_telemetry::facts::KEYS;
use vellum_telemetry::{Consent, Event, State, Telemetry};

use crate::harness::{COMMIT, PATIENCE, answer, data_dir, settle, start, stub};

/// The four events the app's start and its tier logic send.
fn start_events() -> Vec<Event> {
    vec![
        Event::AppStarted {
            first_frame_ms: 850,
            launch_wait_ms: Some(38_600),
            host_ms: None,
            last_run_clean: false,
        },
        Event::ConsentAnswered,
        Event::TierChosen {
            setting: "automatic".to_owned(),
            median_ms: Some(1.5),
            slowest_ms: Some(2.0),
            tier: "enhanced".to_owned(),
        },
        Event::TierChanged {
            from: "enhanced".to_owned(),
            to: "baseline".to_owned(),
            reason: "rate_rule".to_owned(),
        },
    ]
}

/// Fills every common property the app supplies, so that each of [`KEYS`] is known.
fn fill_facts(telemetry: &Telemetry) {
    telemetry.update_facts(|facts| {
        facts.os_version = Some("15.0".to_owned());
        facts.cpu_brand = Some("Fake CPU".to_owned());
        facts.cores = Some(8);
        facts.memory_gb = Some(16);
        facts.set_build(COMMIT, "");
        facts.set_host(2 << 16 | 6, Some("def456"));
        facts.set_adapter("Fake GPU", "metal");
        facts.set_display(2560, 1440, 2.0, 120.0);
        facts.set_tier("enhanced");
        facts.set_locale("english");
        facts.set_input_kind("mouse");
    });
}

fn names(batch: &Value) -> Vec<&str> {
    batch["batch"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["event"].as_str().unwrap())
        .collect()
}

#[test]
fn each_start_event_is_posted_with_the_common_properties_and_the_install_id() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    fill_facts(&telemetry);
    let install = telemetry.install_id().unwrap();
    for event in start_events() {
        telemetry.record(&event);
    }
    settle(&telemetry);

    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.path, "/batch/");
    let body = request.json();
    assert_eq!(
        names(&body),
        [
            "app_started",
            "consent_answered",
            "tier_chosen",
            "tier_changed"
        ]
    );
    for (sent, event) in body["batch"].as_array().unwrap().iter().zip(start_events()) {
        assert_eq!(sent["distinct_id"], install.as_str());
        let properties = sent["properties"].as_object().unwrap();
        for key in KEYS {
            assert!(properties.contains_key(key), "{} lacks {key}", event.name());
        }
        assert_eq!(properties["$ip"], Value::Null);
        assert_eq!(properties["$geoip_disable"], Value::Bool(true));
        assert_eq!(properties["channel"], "");
        assert_eq!(properties["input_kind"], "mouse");
        for (key, value) in event.properties() {
            assert_eq!(properties[&key], value, "{} property {key}", event.name());
        }
    }
    let first = &body["batch"][0]["properties"];
    assert_eq!(first["first_frame_ms"], 850);
    assert_eq!(first["launch_wait_ms"], 38_600);
    assert_eq!(first["last_run_clean"], false);
}

#[test]
fn with_both_switches_off_no_event_is_sent() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::NO, &origin);
    for event in start_events() {
        telemetry.record(&event);
    }
    settle(&telemetry);
    assert!(requests.recv_timeout(Duration::from_millis(100)).is_err());
    assert!(telemetry.spool_folder().entries().is_empty());
}

#[test]
fn after_the_first_hour_only_the_always_sent_events_pass() {
    let data = data_dir();
    let state = State {
        match_tenths: 600,
        ..State::default()
    };
    state.save(&data.0).unwrap();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    assert_eq!(telemetry.match_tenths(), 600);
    for event in start_events() {
        telemetry.record(&event);
    }
    settle(&telemetry);

    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(names(&request.json()), ["app_started", "tier_chosen"]);
}

#[test]
fn just_under_the_first_hour_every_event_passes() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    telemetry.set_match_tenths(599);
    telemetry.record(&start_events()[3]);
    settle(&telemetry);
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(names(&request.json()), ["tier_changed"]);
}

#[test]
fn match_started_and_game_finished_omit_none_properties() {
    let data = data_dir();
    let (origin, requests) = stub(vec![answer(200, "{}")]);
    let (telemetry, _clock) = start(&data.0, Consent::YES, &origin);
    telemetry.record(&Event::MatchStarted {
        decks: vec![
            "legacy-jeskai-control".to_owned(),
            "legacy-jeskai-control".to_owned(),
        ],
        effort: "75".to_owned(),
        game: None,
    });
    telemetry.record(&Event::GameFinished {
        result: "win".to_owned(),
        turns: 8,
        duration_s: 12.5,
        frame_ms: None,
        late_frames: Some(0),
        decision_thinking_ms: None,
        decision_wall_ms: None,
        peak_memory_mb: None,
        errors: std::collections::BTreeMap::new(),
        game: Some("100-1".to_owned()),
    });
    settle(&telemetry);

    let request = requests.recv_timeout(PATIENCE).unwrap();
    let batch = request.json();
    let started = &batch["batch"][0]["properties"];
    assert!(!started.as_object().unwrap().contains_key("game"));
    let finished = &batch["batch"][1]["properties"];
    assert_eq!(finished["game"], "100-1");
    assert_eq!(finished["late_frames"], 0);
    for absent in [
        "frame_ms",
        "decision_thinking_ms",
        "decision_wall_ms",
        "peak_memory_mb",
    ] {
        assert!(!finished.as_object().unwrap().contains_key(absent));
    }
}
