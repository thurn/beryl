//! `vanish`: the card or ability goes from where it is with no flight. It stays where it was
//! for the whole step, fading as the web interface's `dissolve` does (`Shape::Fading`), and
//! at the step's end it is at its new place, or gone when the act leaves it none. An ability
//! that finishes has a step of no duration and is cut at once. The look of its going (ash,
//! white light, a glow) is the step's effect, drawn apart from this motion.
//!
//! A permanent that a resolving spell or ability destroys is struck by a bolt from it first:
//! the step's timing then names a `launch` and a `hit` phase, the bolt flies from the step's
//! cause to the permanent between them, and the permanent is held where it lies until the bolt
//! lands and fades from then to the step's end.

use super::{Interval, StepIn, StepOut};
use crate::light::{Flow, StreakRun};
use kit_base::pose::{Curve, Segment, Shape};

pub const BUILT: bool = true;

/// How long what a card that vanishes made room for takes to close up once it has gone, as a
/// share of the step that took it, where its timing names no time of its own
/// (`StepTiming::closes`): the row closes up only after the card is gone. The web interface's
/// `CLOSES` and `roomIn` in `ui/src/stage/tracks.ts`.
pub const CLOSES: f64 = 0.4;

/// A bolt quickens all the way to what it strikes, as a streak does: the web stage's `into`,
/// `x²`, which this cubic Bezier is exactly.
const QUICKENS: Curve = Curve {
    x1: 1.0 / 3.0,
    y1: 0.0,
    x2: 2.0 / 3.0,
    y2: 1.0 / 3.0,
};

pub fn play(step: &StepIn<'_>, out: &mut StepOut<'_>) {
    super::showcase::put_away(step, out);
    let (Some(subject), Some(from), Some(to)) = (step.subject, step.from, step.to) else {
        return;
    };
    let mut fades = step.own;
    if let (Some(hit), Some(cause)) = (bolt_lands(step), step.cause) {
        out.streak(StreakRun {
            flow: Flow::Bolt,
            from: Some(cause),
            to: subject,
            amount: 1,
            over: Interval {
                from: step.own.from,
                to: hit,
            },
            curve: QUICKENS,
            step: step.number,
        });
        // The permanent is held where it lies while the bolt flies: the first part of the
        // step's motion, which the fading part follows at once.
        out.segment(
            subject,
            Segment::between(
                from,
                from,
                Interval {
                    from: step.own.from,
                    to: hit,
                },
                Curve::LINEAR,
            ),
        );
        fades.from = hit;
    }
    out.segment(
        subject,
        Segment {
            shape: Shape::Fading,
            ..Segment::between(from, to, fades, step.curve)
        },
    );
}

/// When the bolt that strikes the step's subject first lands, on the script's clock: the step's
/// `hit` phase, where its timing names a `launch` phase too.
fn bolt_lands(step: &StepIn<'_>) -> Option<u64> {
    let phases = &step.timing.phases;
    phases.iter().find(|phase| phase.name == "launch")?;
    let hit = phases.iter().find(|phase| phase.name == "hit")?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a share from 0 to 1 of a step that lasts about a second"
    )]
    let offset = (hit.at.clamp(0.0, 1.0) * step.own.duration() as f64) as u64;
    Some(step.own.from + offset)
}
