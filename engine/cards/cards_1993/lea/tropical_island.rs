// Generated from the card store by `just card header`: notes go below the end marker.
//! Tropical Island
//! Land — Forest Island
//!
//! ({T}: Add {G} or {U}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TropicalIsland
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::TropicalIsland;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Tropical Island pays for green and blue spells")
                .battlefield(P0, &[LAND, Card::Mountain, Card::Mountain])
                .hand(P0, &[LAND, Prop::GreenCreature, Prop::Vanilla])
                .actions(&[
                    ME.has_subtype(LAND, Subtype::Forest, true),
                    ME.has_subtype(LAND, Subtype::Island, true),
                    ME.casts(Prop::GreenCreature),
                    Resolve,
                    ME.controls(Prop::GreenCreature, 1),
                    ME.plays(LAND),
                    ME.casts(Prop::Vanilla),
                    Resolve,
                    ME.controls(Prop::Vanilla, 1),
                    ME.tapped(LAND, 2),
                ]),
        ];
}
