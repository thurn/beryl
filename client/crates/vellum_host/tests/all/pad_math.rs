//! The left stick's directions and a held direction's repeats, from the numbers of
//! `data/client/input.json`, with no device and no clock.

use kit_base::data::input::Pad;
use vellum_host::pad_math::{Direction, Held, quantise};

fn pad() -> Pad {
    crate::test_data::data().input.pad
}

#[test]
fn inside_the_dead_zone_gives_none() {
    let pad = pad();
    let inside = pad.dead_zone * 0.9;
    assert_eq!(quantise(&pad, None, 0.0, 0.0), None);
    assert_eq!(quantise(&pad, None, inside, 0.0), None);
    assert_eq!(quantise(&pad, None, 0.0, -inside), None);
}

#[test]
fn each_of_the_four_directions() {
    let pad = pad();
    assert_eq!(quantise(&pad, None, 0.0, 1.0), Some(Direction::Up));
    assert_eq!(quantise(&pad, None, 0.0, -1.0), Some(Direction::Down));
    assert_eq!(quantise(&pad, None, -1.0, 0.0), Some(Direction::Left));
    assert_eq!(quantise(&pad, None, 1.0, 0.0), Some(Direction::Right));
}

#[test]
fn a_diagonal_goes_to_the_larger_axis() {
    let pad = pad();
    assert_eq!(quantise(&pad, None, 0.8, 0.6), Some(Direction::Right));
    assert_eq!(quantise(&pad, None, 0.6, -0.8), Some(Direction::Down));
    assert_eq!(quantise(&pad, None, -0.7, 0.9), Some(Direction::Up));
}

#[test]
fn a_stick_wobbling_at_the_boundary_does_not_flicker() {
    let pad = pad();
    let enter = pad.dead_zone + 0.01;
    let wobble = pad.dead_zone - pad.hysteresis * 0.5;
    let leave = pad.dead_zone - pad.hysteresis - 0.01;
    let mut current = None;
    current = quantise(&pad, current, enter, 0.0);
    assert_eq!(current, Some(Direction::Right));
    // Between the two thresholds the direction stays, however often the stick crosses
    // the dead zone's edge.
    for _ in 0..4 {
        current = quantise(&pad, current, wobble, 0.0);
        assert_eq!(current, Some(Direction::Right));
        current = quantise(&pad, current, enter, 0.0);
        assert_eq!(current, Some(Direction::Right));
    }
    assert_eq!(quantise(&pad, current, leave, 0.0), None);
    // Once it ended, the same wobble position does not start it again.
    assert_eq!(quantise(&pad, None, wobble, 0.0), None);
}

#[test]
fn the_first_repeat_comes_after_the_delay_then_at_the_interval() {
    let pad = pad();
    let held = Held::new(Direction::Left, 1_000);
    let first = 1_000 + pad.repeat_delay_ms;
    assert_eq!(held.due(&pad, 1_000, first - 1), 0);
    assert_eq!(held.due(&pad, first - 1, first), 1);
    let second = first + pad.repeat_interval_ms;
    assert_eq!(held.due(&pad, first, second - 1), 0);
    assert_eq!(held.due(&pad, first, second), 1);
    // A long frame owes every repeat it skipped.
    assert_eq!(held.due(&pad, 1_000, second + pad.repeat_interval_ms), 3);
}

#[test]
fn no_repeat_is_due_after_release() {
    let pad = pad();
    let mut held = Held::new(Direction::Up, 0);
    let first = pad.repeat_delay_ms;
    held.release(first + 1);
    held.release(first + 10_000);
    assert_eq!(held.due(&pad, 0, first + 1_000), 1);
    assert_eq!(held.due(&pad, first + 1, first + 1_000_000), 0);
    let mut early = Held::new(Direction::Up, 0);
    early.release(first - 1);
    assert_eq!(early.due(&pad, 0, first + 1_000), 0);
}
