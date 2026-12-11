//! A panic event lists the loaded binaries in `debug_meta`, so that Sentry can match each frame's
//! address to the debug file uploaded for its binary, and the scrubber changes only their paths.

use std::path::Path;
use std::sync::{Arc, PoisonError};

use serde_json::{Value, json};
use vellum_shell::Scrubber;
use vellum_telemetry::{Consent, Telemetry};

use super::{TURN, home, host, panic_on_thread, parse_envelope, report, report_with_journal};
use crate::harness::{data_dir, start, stub};

/// The event of the one envelope in `telemetry`'s spool.
fn spooled_event(telemetry: &Telemetry) -> Value {
    let entries = telemetry.spool_folder().entries();
    assert_eq!(entries.len(), 1, "{entries:?}");
    let item = telemetry.spool_folder().read(&entries[0]).unwrap();
    parse_envelope(&item.body).event
}

fn address(value: &Value) -> u64 {
    u64::from_str_radix(value.as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
}

/// The image of `event` whose file is this test binary.
fn own_image(event: &Value) -> Value {
    let me = std::env::current_exe().unwrap();
    let me = me.file_name().unwrap().to_str().unwrap();
    event["debug_meta"]["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|image| {
            image["code_file"]
                .as_str()
                .is_some_and(|file| Path::new(file).ends_with(me))
        })
        .cloned()
        .unwrap_or_else(|| panic!("the test binary is not among the images: {event}"))
}

#[test]
fn a_panic_event_lists_the_binaries_its_frames_fall_in() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let _reporter = report(&telemetry, &data.0);
    panic_on_thread("table", "a panic with images".to_owned());

    let event = spooled_event(&telemetry);
    let image = own_image(&event);
    assert!(image["debug_id"].is_string(), "{image}");
    let start = address(&image["image_addr"]);
    let end = start + image["image_size"].as_u64().unwrap();
    // The panic's own frames, in this binary, fall inside the image the event lists for it.
    let frames = event["exception"]["values"][0]["stacktrace"]["frames"]
        .as_array()
        .unwrap();
    assert!(
        frames.iter().any(|frame| frame
            .get("instruction_addr")
            .is_some_and(|at| (start..end).contains(&address(at)))),
        "no frame falls in {image}: {frames:?}"
    );
}

#[test]
fn the_scrubber_leaves_debug_ids_alone() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let debug_id = {
        let data = data_dir();
        let (origin, _requests) = stub(Vec::new());
        let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
        let _reporter = report(&telemetry, &data.0);
        panic_on_thread("first", "learn the debug id".to_owned());
        own_image(&spooled_event(&telemetry))["debug_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // A user name that spells the first group of this binary's debug id, as `cafe` or `beef`
    // might, which a scrubber that saw the id would replace.
    let user = debug_id.split('-').next().unwrap();
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let scrubber = Scrubber::new(&home(), user, &host(), &data.0.to_string_lossy());
    let _reporter = report_with_journal(&telemetry, scrubber, Arc::new(|| json!([])));
    panic_on_thread("second", format!("a panic for {user}"));

    let event = spooled_event(&telemetry);
    assert_eq!(own_image(&event)["debug_id"], debug_id.as_str());
    // The rest of the event is still scrubbed.
    assert_eq!(
        event["exception"]["values"][0]["value"],
        "a panic for USER"
    );
}
