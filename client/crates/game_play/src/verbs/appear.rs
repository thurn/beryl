//! `appear`: an object fades in at its resting place. A spell copy also grows into place.

use super::{StepIn, StepOut};
use kit_base::pose::{Pose, Segment};

pub const BUILT: bool = true;

pub fn play(step: &StepIn<'_>, out: &mut StepOut<'_>) {
    let (Some(subject), Some(to)) = (step.subject, step.to) else {
        return;
    };
    let mut from = Pose { opacity: 0.0, ..to };
    // The copy grows over the trigger's face (`3SEgIYXJgdQ 44:51.37–44:51.67`).
    if step.timing.case.as_deref() == Some("spell copy") {
        from.scale *= 0.3;
    }
    out.segment(subject, Segment::between(from, to, step.own, step.curve));
}
