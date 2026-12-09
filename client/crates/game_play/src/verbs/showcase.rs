//! `showcase`: the card stays where it lies, and its face joins the Revealed Cards pile at the top
//! left of the screen, growing into its place there over the step (`Shape::Grown`). The face is a
//! span the table shows until a script with a reset, until another cause reveals cards
//! (`Span::Revealed`), or until the card goes into a library (`put_away`); the table draws it
//! from the record the step's act holds (`Table::reveal`).

use vellum_protocol::protocol::ZoneName;
use vellum_protocol::script::{Act, Span as Edge};

use super::{Interval, StepIn, StepOut};
use crate::light::{Span, SpanChange};

pub const BUILT: bool = true;

pub fn play(step: &StepIn<'_>, out: &mut StepOut<'_>) {
    // The card's own record may have changed: the face it shows, now known.
    out.instant();
    let Act::Showcase { object } = step.act else {
        return;
    };
    out.span(SpanChange {
        span: Span::Revealed {
            slot: object.slot,
            cause: step.cause,
        },
        end: Edge::Begin,
        over: step.own,
        step: step.number,
    });
}

/// The face of a card that a `fly` or `vanish` step puts into a library leaves the Revealed Cards
/// pile as the step begins (UI Conventions, "The Revealed Cards between reveals"). The pile names
/// its faces by slot, and a library deals its slots other cards when it is shuffled, so the face
/// no longer says what that slot holds. Without this, the hand a player revealed for a free
/// mulligan stayed in the pile after it went back into the shared library, and read as the
/// opponent's new hand shown face up.
pub fn put_away(step: &StepIn<'_>, out: &mut StepOut<'_>) {
    let (Act::Fly { object, .. }
    | Act::Vanish {
        object: Some(object),
        ..
    }) = step.act
    else {
        return;
    };
    if object.zone != ZoneName::Library {
        return;
    }
    out.span(SpanChange {
        span: Span::Revealed {
            slot: object.slot,
            cause: None,
        },
        end: Edge::End,
        over: Interval {
            from: step.own.from,
            to: step.own.from,
        },
        step: step.number,
    });
}
