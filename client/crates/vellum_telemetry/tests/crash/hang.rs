//! Freeze reports: a call marked with `hang::enter` that runs past the watchdog's limit writes
//! one "Vellum froze" event, with the call's location and, on macOS, the frozen thread's stack
//! and the binaries it runs in; calls that return in time write nothing.

use std::panic::Location;
use std::sync::PoisonError;
use std::time::Duration;

use vellum_telemetry::{Consent, Kind, hang};

use super::{TURN, parse_envelope, report};
use crate::harness::{data_dir, eventually, start, stub};

/// The watchdog's limit in these tests, in place of the app's ten seconds.
const AFTER: Duration = Duration::from_millis(100);

/// Holds a marked call open on a thread of its own for `held`, as a frozen host call would.
fn run_call(held: Duration) {
    std::thread::Builder::new()
        .name("host".to_owned())
        .spawn(move || {
            let _running = hang::enter(Location::caller());
            frozen(held);
        })
        .unwrap()
        .join()
        .unwrap();
}

/// A function of this crate's own on the frozen thread's stack, so the test can tell that the
/// stack was read from that thread and not from the watchdog's.
#[inline(never)]
fn frozen(held: Duration) {
    std::thread::sleep(held);
    std::hint::black_box(());
}

#[test]
fn a_call_that_does_not_return_is_reported_once_as_a_freeze() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let reporter = report(&telemetry, &data.0);
    let _watch = reporter.watch_hangs(AFTER).unwrap();
    run_call(AFTER * 6);

    eventually("the freeze is spooled", || {
        !telemetry.spool_folder().entries().is_empty()
    });
    let entries = telemetry.spool_folder().entries();
    assert_eq!(entries.len(), 1, "one call is one report: {entries:?}");
    assert_eq!(entries[0].kind, Kind::Envelope);
    let parsed = parse_envelope(&telemetry.spool_folder().read(&entries[0]).unwrap().body);
    let event = parsed.event;
    assert_eq!(event["message"], "Vellum froze", "{event}");
    // Sentry leaves out the level `error`, its default.
    assert!(
        event.get("level").is_none_or(|level| level == "error"),
        "{event}"
    );
    assert_eq!(event["tags"]["hang"], "true");
    let call = event["tags"]["hang_call"].as_str().unwrap();
    assert!(call.contains("hang.rs:"), "{call}");
    assert!(event["extra"]["hang_seconds"].is_u64());
    assert_eq!(
        event["extra"]["journal"][0]["message"],
        "opened the journal"
    );
    assert!(parsed.attachments.contains_key("journal.jsonl.gz"));
    let thread = &event["threads"]["values"][0];
    assert_eq!(thread["crashed"], true);
    if cfg!(target_os = "macos") {
        let frames = thread["stacktrace"]["frames"].as_array().unwrap();
        assert!(frames.len() > 3, "{thread}");
        let images = event["debug_meta"]["images"].as_array().unwrap();
        let address = |value: &serde_json::Value| {
            u64::from_str_radix(value.as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
        };
        // Every frame of this test's own code falls in an image the event lists, and the
        // address of `frozen` is among the frames, so the stack is the frozen thread's.
        let ranges: Vec<(u64, u64)> = images
            .iter()
            .map(|image| {
                let start = address(&image["image_addr"]);
                (start, start + image["image_size"].as_u64().unwrap())
            })
            .collect();
        let me = std::env::current_exe().unwrap();
        let mine = images
            .iter()
            .position(|image| {
                image["name"]
                    .as_str()
                    .is_some_and(|name| name.ends_with(me.file_name().unwrap().to_str().unwrap()))
            })
            .expect("the test binary is among the images");
        let (start, end) = ranges[mine];
        let ours = frames
            .iter()
            .map(|frame| address(&frame["instruction_addr"]))
            .filter(|&a| a >= start && a < end)
            .count();
        assert!(
            ours >= 2,
            "the stack runs through this test's code: {thread}"
        );
        let frozen = frozen as *const () as u64;
        assert!(
            frames
                .iter()
                .map(|frame| address(&frame["instruction_addr"]))
                .any(|a| a > frozen && a < frozen + 4096),
            "the stack is the frozen thread's: {thread}"
        );
    }
}

#[test]
fn calls_that_return_in_time_write_nothing() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let data = data_dir();
    let (origin, _requests) = stub(Vec::new());
    let (telemetry, _clock) = start(&data.0, Consent::default(), &origin);
    let reporter = report(&telemetry, &data.0);
    let watch = reporter.watch_hangs(AFTER).unwrap();
    for _ in 0..12 {
        run_call(AFTER / 2);
    }
    // Stopping the watchdog waits for its thread, so nothing can be written after this.
    drop(watch);
    assert_eq!(telemetry.spool_folder().entries().len(), 0);
}
