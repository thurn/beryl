//! `flip`: the card turns over where it lies, its `Pose::turn` running from the side it showed
//! as the step began to the side its record now shows, rising and growing while it turns
//! (`Shape::TurnedOver`, with `verbs.flip` of `data/client/verbs.json`). The card shows its old
//! record until the middle of the step, when the `cover` effect obscures the face change.

use super::{StepIn, StepOut};
use kit_base::pose::{Segment, Shape};

pub const BUILT: bool = true;

pub fn play(step: &StepIn<'_>, out: &mut StepOut<'_>) {
    let (Some(subject), Some(from), Some(to)) = (step.subject, step.from, step.to) else {
        return;
    };
    // The script's final view can be available while earlier steps are still playing.
    out.turn(subject, step.own.from + step.own.duration() / 2);
    out.segment(
        subject,
        Segment {
            shape: Shape::TurnedOver(step.verbs.flip),
            ..Segment::between(from, to, step.own, step.curve)
        },
    );
}
