// Generated from the card store by `just card header`: notes go below the end marker.
//! Maze of Ith
//! Land
//!
//! {T}: Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt
//! by that creature this turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MazeOfIth
    .abilities(&[Ability::activated(Cost::TAP)
        .target(&TargetSpec::permanent(Filter::All(&[
            Filter::Types(Types::CREATURE),
            Filter::Attacking,
        ])))
        .effect(&sequence(&[
            Effect::Untap(target()),
            prevent_all_combat_damage(target(), PreventSide::ToAndBy),
        ]))])
    .card();
