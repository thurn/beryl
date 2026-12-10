//! Connects the desktop host's trace to the frame log and bug reports.

use std::time::Instant;

use app_client::Client;
use app_client::command::Request;
use vellum_host::Ticked;
use vellum_host::timing::Timing;
use vellum_session::script::Verb;

use super::{AppFeed, Source};
use crate::field::Measures;
use crate::frame_log::FrameLog;

pub(super) fn start(feed: &AppFeed, epoch: Instant) {
    if let Some(Ok(log)) = feed.log.borrow_mut().as_mut() {
        log.start_trace(epoch);
    }
}

pub(super) fn record(feed: &AppFeed, event: &Timing) {
    if let Some(Ok(log)) = feed.log.borrow_mut().as_mut() {
        if let Timing::Frame(frame) = event {
            let frame = vellum_host::timing::FrameTiming {
                searching: feed.searching,
                ..*frame
            };
            log.timing(&Timing::Frame(frame));
        } else {
            log.timing(event);
        }
    }
}

pub(super) fn freeze(feed: &AppFeed) {
    if let Some(Ok(log)) = feed.log.borrow_mut().as_mut() {
        log.freeze_trace();
    }
}

/// Writes the final summary when the host is about to end the process.
pub(super) fn exiting(feed: &AppFeed) {
    if let Some(Ok(log)) = feed.log.borrow_mut().as_mut() {
        log.exit();
    }
}

pub(super) fn save(feed: &mut AppFeed, request: &Request) {
    let log = feed
        .log
        .borrow_mut()
        .as_mut()
        .and_then(|result| result.as_mut().ok())
        .map(FrameLog::bug_attachment);
    let live = match &feed.source {
        Some(Source::Live(commands)) => Some(commands),
        _ => None,
    };
    feed.bugs.save(request, log, live);
}

pub(super) fn legacy_frame(log: &mut FrameLog, client: &Client, ticked: &Ticked, searching: bool) {
    let verbs: Vec<&str> = if FrameLog::is_late(ticked) {
        client.playing_verbs().map(Verb::name).collect()
    } else {
        Vec::new()
    };
    log.frame(ticked, &verbs, searching);
}

/// Journals the time from process start to the first presented frame, once, in the shape of the
/// telemetry event's `first_frame_ms` field, with the desktop host's launch times where it gave
/// them, and keeps the first frame's time for each game's measures.
pub(super) fn first_frame(measures: &mut Measures) {
    if let Some(ms) = crate::field::first_frame_ms() {
        measures.first_frame(ms);
        let launch = crate::field::launch();
        let mut data = serde_json::json!({ "first_frame_ms": ms });
        for (key, value) in [
            ("launch_wait_ms", launch.launch_wait_ms),
            ("host_ms", launch.host_ms),
        ] {
            if let Some(value) = value {
                data[key] = value.into();
            }
        }
        vellum_session::journal::info("field", "first_frame", data);
    }
}

/// Builds the measures of the game that just ended, with the peak resident memory, and journals
/// them as one record in the shape of the telemetry's `game_finished` event, so that they exist
/// in a run without telemetry.
pub(super) fn game_over(measures: &mut Measures) {
    let finished = measures.game_over(crate::field::peak_memory_bytes());
    vellum_session::journal::info(
        "field",
        "game_over",
        serde_json::to_value(finished).unwrap_or_default(),
    );
}
