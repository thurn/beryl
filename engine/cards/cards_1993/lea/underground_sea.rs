// Generated from the card store by `just card header`: notes go below the end marker.
//! Underground Sea
//! Land — Island Swamp
//!
//! ({T}: Add {U} or {B}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::UndergroundSea
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Black)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Underground Sea pays for blue and black spells")
                .battlefield(
                    P0,
                    &[
                        Card::UndergroundSea,
                        Card::UndergroundSea,
                        Card::Mountain,
                        Card::Mountain,
                        Card::Mountain,
                    ],
                )
                .hand(P0, &[Prop::Vanilla, Prop::FlashCreature])
                .actions(&[
                    ME.casts(Prop::Vanilla),
                    Resolve,
                    ME.casts(Prop::FlashCreature),
                    Resolve,
                    ME.controls(Prop::Vanilla, 1),
                    ME.controls(Prop::FlashCreature, 1),
                ]),
        ];
}
