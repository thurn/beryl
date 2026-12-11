//! Short flights must be judged over their motion, including their eased ends.

use game_play::play::record::StepRecord;
use game_probe::agent::steps::{Sample, step_shown};
use kit_ui::input::Rect;
use vellum_protocol::script::Verb;

#[test]
fn short_eased_flight_passes_but_a_brief_move_still_fails() {
    let end = 240_000_000;
    let step = StepRecord {
        view: 1,
        beat: 0,
        index: 0,
        verb: Verb::Fly,
        subject: Some(1),
        from: 0,
        to: end,
        timed: end,
        key: None,
        cues: [None; 2],
    };
    let samples = |jump: bool| {
        (0..=24)
            .map(|i| {
                let u = i as f32 / 24.0;
                let progress = if jump {
                    if i < 12 { 0.0 } else { 1.0 }
                } else {
                    u * u * (3.0 - 2.0 * u)
                };
                Sample {
                    t: i * 10_000_000,
                    rect: Rect {
                        x: 4.1 * progress,
                        y: 0.0,
                        width: 14.0,
                        height: 10.0,
                    },
                    seen: true,
                    hidden: None,
                }
            })
            .collect::<Vec<_>>()
    };
    let audit = crate::test_data::data().audit;
    assert_eq!(step_shown(&step, 0, end, &samples(false), audit), None);
    assert!(step_shown(&step, 0, end, &samples(true), audit).is_some());
}
