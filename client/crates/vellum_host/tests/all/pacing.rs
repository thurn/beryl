//! The rate rule (`vellum_host::rate`) replayed on frames from the macOS client's frame log.
//!
//! In a fullscreen game on a 120 Hz display, the overlay read "60 target, 60 Hz link" for
//! seconds at a time. Each excerpt under `pacing/` holds the animating frames before one of
//! the rule's steps down to 60 Hz: the window server held presentation to 60 Hz for about a
//! second, so frames waited up to 16 ms for a drawable, while the app's own work took about
//! 0.3 ms and the GPU's main pass under 4 ms. The rule took the wait as the app's and asked
//! for 60 Hz, then stayed there for at least 600 frames (10 seconds) after the hold ended.
//!
//! Each line is one frame: the time since the frame before it, the app's own work (the
//! client's frame, encoding and the present call), its wait for a drawable, and the GPU's last
//! sampled main pass (0 before the first sample), all in nanoseconds, then whether it animated.

use vellum_host::rate::{Paced, RateRule, Step, Thresholds};

/// The thresholds in `data/client/frame-rate.json`, with no settling frames, since each
/// excerpt starts minutes into the run.
const THRESHOLDS: Thresholds = Thresholds {
    settle_frames: 0,
    late_intervals: 1.5,
    window: 240,
    misses: 60,
    room: 0.5,
    up_frames: 600,
    up_misses: 30,
    up_frames_most: 9600,
    lowest_hz: 30,
};

/// One frame of an excerpt.
struct Logged {
    gap: u64,
    work: u64,
    waited: u64,
    gpu: Option<u64>,
}

fn excerpt(text: &str) -> Vec<Logged> {
    text.lines()
        .map(|line| {
            let fields: Vec<u64> = line.split(' ').map(|f| f.parse().unwrap()).collect();
            Logged {
                gap: fields[0],
                work: fields[1],
                waited: fields[2],
                gpu: (fields[3] > 0).then_some(fields[3]),
            }
        })
        .collect()
}

/// Feeds the excerpt to a rule for a 120 Hz display as `FrameLoop::pace` does, with or without
/// the GPU samples, and returns every step with the index of the frame that caused it.
fn replay(text: &str, with_gpu: bool) -> Vec<(usize, Step)> {
    let frames = excerpt(text);
    let mut rule = RateRule::new(120.0, f32::INFINITY, false, THRESHOLDS);
    let mut steps = Vec::new();
    for (index, pair) in frames.windows(2).enumerate() {
        let (before, frame) = (&pair[0], &pair[1]);
        let paced = Paced {
            gap: frame.gap,
            work: frame.work,
            previous: before.work + before.waited,
            previous_work: before.work,
            gpu: if with_gpu { frame.gpu } else { None },
        };
        if let Some(step) = rule.frame(paced) {
            steps.push((index + 1, step));
        }
    }
    steps
}

const EXCERPTS: [(&str, &str); 3] = [
    // The reported moment, turn 40: cards animating while the agent searched.
    ("turn 40", include_str!("pacing/held-60-turn-40.txt")),
    // An earlier report's moment, turn 8, which already read 60 Hz.
    ("turn 8", include_str!("pacing/held-60-turn-8.txt")),
    // A table with no game animation running and the agent not searching.
    ("no verbs", include_str!("pacing/held-60-no-verbs.txt")),
];

#[test]
fn the_logged_frames_stepped_down_without_gpu_samples() {
    // The rule as it ran: each excerpt ends on the frame that asked for 60 Hz.
    for (name, text) in EXCERPTS {
        let last = text.lines().count() - 1;
        assert_eq!(
            replay(text, false),
            vec![(last, Step::Rate(60.0))],
            "{name}"
        );
    }
}

#[test]
fn a_window_server_hold_keeps_the_display_rate() {
    for (name, text) in EXCERPTS {
        assert_eq!(replay(text, true), vec![], "{name}");
    }
}
