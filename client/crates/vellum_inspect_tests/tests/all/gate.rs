//! The frames `rank` picks for the instruction-count gate, and a playback's shape.

use kit_frame::frame::{Frame, Role, Work};
use vellum_inspect::gate::{Phase, REST_FRAMES, play, rank, total};

#[test]
fn rank_picks_the_frames_with_the_most_work() {
    // The first frame of the flight compiles the steps under way and lays out their tracks,
    // and frame zero places the initial board, so those two rank highest. The intervening rest
    // frames only draw the rows, while the flight also evaluates tracks for the cards in view.
    for name in ["stress-255", "stress-1024"] {
        let ranked = rank(name).expect("a gated board");
        assert!(ranked[..2].contains(&REST_FRAMES), "{name}: {ranked:?}");
        assert!(
            ranked
                .iter()
                .all(|&frame| frame == 0 || frame >= REST_FRAMES),
            "{name}: {ranked:?}"
        );
    }
    assert_eq!(rank("no-such-board"), None);
}

#[test]
fn rank_counts_the_objects_a_frame_places() {
    // A view whose script moves cards between zones is compiled step by step, and each step
    // places the rows it changed again. Only `Work::placed` counts that work, so a frame that
    // places objects must weigh more than the same frame would without them. Whether such a
    // frame is among the ranked ones depends on what else the board does in other frames, such
    // as listing focus targets, so the test compares weights and not ranks. A frame at rest
    // places nothing.
    let mut most = None;
    let mut at_rest = 0;
    assert!(play("verbs-zones", |moment, frame| {
        if most.is_none_or(|work: Work| frame.work.placed > work.placed) {
            most = Some(frame.work);
        }
        if moment.phase == Phase::Rest {
            at_rest += frame.work.placed;
        }
    }));
    let work = most.expect("verbs-zones plays frames");
    assert!(work.placed > 0, "no frame of verbs-zones placed an object");
    let without = Work { placed: 0, ..work };
    assert!(total(work) > total(without), "placed objects add no weight");
    assert_eq!(at_rest, 0, "frames at rest placed objects");
}

#[test]
fn a_stress_board_rests_then_flies_until_its_script_ends() {
    for name in ["stress-255", "stress-1024"] {
        let mut phases = Vec::new();
        assert!(play(name, |moment, frame| {
            phases.push(moment.phase);
            if moment.phase == Phase::Rest {
                assert_eq!(frame.work.segments, 0, "{name} frame {}", moment.frame);
            }
        }));
        // The first view is a reset, which the first frame takes and shows at once.
        assert_eq!(phases[0], Phase::Flight, "{name}");
        assert_eq!(
            phases[1..REST_FRAMES],
            [Phase::Rest; REST_FRAMES - 1],
            "{name}"
        );
        // The 40 flights take 39 staggers of 30 ms and one flight of 420 ms: 1,590 ms, or 96
        // frames at 60 a second, and the frame that shows the board at rest after them.
        assert_eq!(phases.len() - REST_FRAMES, 97, "{name}");
    }
}

#[test]
fn a_recorded_board_plays_every_view() {
    // `pay-default` opens prompts, so some of its frames lay out text.
    let mut texts = 0;
    let mut frames = 0;
    assert!(play("pay-default", |_, frame| {
        frames += 1;
        texts += frame.work.text_runs;
    }));
    // Its views each wait 30 frames for the one before, and there are more than two.
    assert!(frames > 2 * REST_FRAMES, "{frames} frames");
    assert!(texts > 0, "no frame of pay-default laid out text");
}

#[test]
fn a_flight_draws_only_the_cards_the_rows_show() {
    // A battlefield row too long for the window shows a window of its cards, and the rest rest
    // undrawn at its end, above the last card shown. While the 40 permanents fly, the cards
    // that stay slide along their rows; one out of view before and after the flight must stay
    // undrawn, or it covers the row's last card and the frame draws the whole battlefield.
    for name in ["stress-255", "stress-1024"] {
        let mut at_rest = 0;
        let mut most_in_flight = 0;
        // The cards drawn, not the records: each permanent also writes the records of its
        // badges.
        let cards = |frame: &Frame| {
            (frame.resolved.iter())
                .filter(|element| element.role == Role::Card)
                .count()
        };
        assert!(play(name, |moment, frame| match moment.phase {
            Phase::Rest => at_rest = at_rest.max(cards(frame)),
            Phase::Flight if moment.frame >= REST_FRAMES => {
                most_in_flight = most_in_flight.max(cards(frame));
            }
            Phase::Flight => {}
        }));
        // The flying cards, which were all shown before they took off, are the only ones a
        // flight may add.
        assert!(
            most_in_flight <= at_rest + 40,
            "{name}: {most_in_flight} cards drawn in flight, {at_rest} at rest"
        );
    }
}
