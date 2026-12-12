// Generated from the card store by `just card header`: notes go below the end marker.
//! Black Knight {B}{B}
//! Creature — Human Knight, 2/2
//!
//! First strike (This creature deals combat damage before creatures without first strike.)
//! Protection from white (This creature can't be blocked, targeted, dealt damage, or enchanted by
//! anything white.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BlackKnight
    .keywords(Keywords::FIRST_STRIKE)
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: this(),
        condition: None,
        modifications: &[Modification::AddProtection(Protection::Colors(
            Colors::WHITE,
        ))],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // A white targeted spell can't choose Black Knight, so another creature is its only
        // target.
        Scenario::new("Black Knight can't be targeted by a white spell")
            .interaction(&[Card::SwordsToPlowshares])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::BlackKnight, Prop::Vanilla])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Card::SwordsToPlowshares])
            .actions(&[
                THEM.casts(Card::SwordsToPlowshares),
                Resolve,
                ME.controls(Card::BlackKnight, 1),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
            ]),
    ];
}
