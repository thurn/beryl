//! Identifies game subjects in the toolkit's timed effects and comparison records.

use kit_frame::frame::{EffectTarget, ElementId};
use vellum_protocol::protocol::{ObjectId, Side};
use vellum_protocol::script::Subject;

/// The label of each player's effects, by side. The third player on are numbered after the
/// side they sit at.
const PLAYERS: [&str; 6] = [
    "you",
    "opponent",
    "opponent2",
    "opponent3",
    "opponent4",
    "opponent5",
];

/// The same target key is used when compiling an effect and when painting its subject.
#[must_use]
pub const fn target(subject: Subject) -> EffectTarget {
    match subject {
        Subject::Object { slot } => EffectTarget::Key(ElementId(slot.0 as u32)),
        Subject::Ability { id } => EffectTarget::Numbered {
            prefix: "a",
            number: id,
        },
        Subject::Player { player } => EffectTarget::Label(PLAYERS[player.index()]),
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
        EffectTarget::Label(label) => {
            let index = PLAYERS.iter().position(|player| *player == label)?;
            Some(Subject::Player {
                player: Side::new(u8::try_from(index).ok()?),
            })
        }
        EffectTarget::Numbered { .. } => None,
    }
}

/// The first badge in a player's counter row.
#[must_use]
pub const fn player_counters(side: Side) -> EffectTarget {
    EffectTarget::Label(match side.index() {
        0 => "your-counters",
        1 => "opponent-counters",
        2 => "opponent2-counters",
        3 => "opponent3-counters",
        4 => "opponent4-counters",
        _ => "opponent5-counters",
    })
}
