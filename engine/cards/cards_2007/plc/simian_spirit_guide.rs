// Generated from the card store by `just card header`: notes go below the end marker.
//! Simian Spirit Guide {2}{R}
//! Creature — Ape Spirit, 2/2
//!
//! Exile this card from your hand: Add {R}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SimianSpiritGuide
    .abilities(&[Ability::mana(
        Cost::of_parts(&[CostPart::This(CostAction::Exile)]),
        ManaSet::one(ManaColor::Red),
    )
    .in_hand()])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GUIDE: &str = Card::SimianSpiritGuide;
    const BOLT: &str = Card::LightningBolt;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("exiling it from hand pays the red for a spell")
                .interaction(&[BOLT])
                .hand(P0, &[GUIDE, BOLT])
                .actions(&[
                    ME.casts(BOLT),
                    ME.targets_player(THEM),
                    ME.has(Zone::Exile, GUIDE, 1),
                    Resolve,
                    THEM.life(17),
                ]),
        ];
}
