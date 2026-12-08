// Generated from the card store by `just card header`: notes go below the end marker.
//! Volcanic Island
//! Land — Island Mountain
//!
//! ({T}: Add {U} or {R}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VolcanicIsland
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Red)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::VolcanicIsland;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Volcanic Island pays for blue and red spells")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[LAND, LAND, Card::Forest])
            .hand(P0, &[Prop::Vanilla, Card::LightningBolt])
            .actions(&[
                ME.has_subtype(LAND, Subtype::Island, true),
                ME.has_subtype(LAND, Subtype::Mountain, true),
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
            ]),
        Scenario::new("Wasteland can destroy Volcanic Island")
            .interaction(&[Card::Wasteland])
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[LAND, Card::Plains])
            .actions(&[
                ME.activates(Card::Wasteland, 1),
                ME.targets(LAND),
                Resolve,
                THEM.has(Zone::Graveyard, LAND, 1),
                THEM.controls(Card::Plains, 1),
            ]),
        Scenario::new("Blood Moon takes away Volcanic Island's Island subtype")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[LAND, Card::Forest])
            .battlefield(P1, &[Card::BloodMoon])
            .hand(P0, &[Card::Plains, Prop::Vanilla])
            .actions(&[
                ME.has_subtype(LAND, Subtype::Island, false),
                ME.has_subtype(LAND, Subtype::Mountain, true),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}
