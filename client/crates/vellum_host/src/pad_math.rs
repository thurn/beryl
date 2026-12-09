//! What the host does with a controller's left stick, as pure functions: `quantise` turns a
//! stick position into a d-pad-like `Direction`, and `Held` says when a held direction
//! repeats. Neither reads a device or a clock; the host passes in positions and times (in
//! milliseconds on any clock it likes), so both are tested without hardware. The numbers are
//! `kit_base::data::input::Pad`, from `data/client/input.json`.

use kit_base::data::input::Pad;

/// One of the four directions of a d-pad.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// The direction a stick at `(x, y)` gives, each axis from -1 to 1 with positive `y` up.
/// `current` is the direction the stick gave last time, if any.
///
/// A stick inside `pad.dead_zone` of the centre gives no direction. Once a direction is
/// given, the stick must come back inside `pad.dead_zone - pad.hysteresis` to end it, so a
/// stick resting at the edge of the dead zone does not flicker on and off. The axis with the
/// larger magnitude wins; a tie goes to the horizontal axis.
#[must_use]
pub fn quantise(pad: &Pad, current: Option<Direction>, x: f32, y: f32) -> Option<Direction> {
    let distance = x.hypot(y);
    let threshold = if current.is_some() {
        (pad.dead_zone - pad.hysteresis).max(0.0)
    } else {
        pad.dead_zone
    };
    // A zero threshold must still reject a stick exactly at the centre.
    if distance < threshold || distance == 0.0 {
        return None;
    }
    Some(if y.abs() > x.abs() {
        if y > 0.0 {
            Direction::Up
        } else {
            Direction::Down
        }
    } else if x > 0.0 {
        Direction::Right
    } else {
        Direction::Left
    })
}

/// A direction being held: the host sends the direction when it starts, then a `Repeat`
/// at each time `due` counts, until it is released.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Held {
    pub direction: Direction,
    pub started_ms: u64,
    released_ms: Option<u64>,
}

impl Held {
    #[must_use]
    pub fn new(direction: Direction, started_ms: u64) -> Self {
        Self {
            direction,
            started_ms,
            released_ms: None,
        }
    }

    /// Ends the hold at `at_ms`: no repeat is due after it. A second call keeps the first.
    pub fn release(&mut self, at_ms: u64) {
        self.released_ms.get_or_insert(at_ms);
    }

    /// The number of repeats due in the time after `from_ms` up to and including `to_ms`.
    /// The first repeat is `pad.repeat_delay_ms` after the start and each later one
    /// `pad.repeat_interval_ms` after the one before. A host calls it each frame with the
    /// previous frame's time and this frame's.
    #[must_use]
    pub fn due(&self, pad: &Pad, from_ms: u64, to_ms: u64) -> u64 {
        let end = self
            .released_ms
            .map_or(to_ms, |released| released.min(to_ms));
        self.repeats_by(pad, end)
            .saturating_sub(self.repeats_by(pad, from_ms.min(end)))
    }

    /// How many repeats have happened by `at_ms`.
    fn repeats_by(&self, pad: &Pad, at_ms: u64) -> u64 {
        let first = self.started_ms.saturating_add(pad.repeat_delay_ms);
        if at_ms < first {
            return 0;
        }
        1 + (at_ms - first) / pad.repeat_interval_ms.max(1)
    }
}
