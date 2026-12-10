//! Identifies game subjects in the toolkit's timed effects and comparison records.

use kit_frame::frame::{EffectTarget, ElementId};
use vellum_protocol::protocol::{ObjectId, Side};
use vellum_protocol::script::Subject;

/// The same target key is used when compiling an effect and when painting its subject.
#[must_use]
pub const fn target(subject: Subject) -> EffectTarget {
    match subject {
        Subject::Object { slot } => EffectTarget::Key(ElementId(slot.0 as u32)),
        Subject::Ability { id } => EffectTarget::Numbered {
            prefix: "a",
            number: id,
        },
        Subject::Player { player: Side::YOU } => EffectTarget::Label("you"),
        Subject::Player {
            player: Side::OPPONENT,
        } => EffectTarget::Label("opponent"),
        Subject::Player { .. } => panic!("two seats"),
    }
}

/// The subject whose pose a timed effect follows.
#[must_use]
pub fn subject(target: EffectTarget) -> Option<Subject> {
    match target {
        EffectTarget::Key(ElementId(slot)) => Some(Subject::Object {
            slot: ObjectId(u16::try_from(slot).ok()?),
        }),
        EffectTarget::Numbered {
            prefix: "a",
            number,
        } => Some(Subject::Ability { id: number }),
        EffectTarget::Label("you") => Some(Subject::Player { player: Side::YOU }),
        EffectTarget::Label("opponent") => Some(Subject::Player {
            player: Side::OPPONENT,
        }),
        _ => None,
    }
}

/// The first badge in a player's counter row.
#[must_use]
pub const fn player_counters(side: Side) -> EffectTarget {
    EffectTarget::Label(match side {
        Side::YOU => "your-counters",
        Side::OPPONENT => "opponent-counters",
        _ => panic!("two seats"),
    })
}
