// Generated from the card store by `just card header`: notes go below the end marker.
//! Quirion Ranger {G}
//! Creature — Elf Ranger, 1/1
//!
//! Return a Forest you control to its owner's hand: Untap target creature. Activate only once each
//! turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::QuirionRanger
    .abilities(&[
        Ability::activated(Cost::of_parts(&[CostPart::return_to_hand(
            Filter::Subtype(Subtype::Forest),
        )]))
        .target(&TargetSpec::creature())
        .effect(&Effect::Untap(target()))
        .once_each_turn(),
    ])
    .card();
