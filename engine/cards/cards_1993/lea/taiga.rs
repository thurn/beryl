// Generated from the card store by `just card header`: notes go below the end marker.
//! Taiga
//! Land — Mountain Forest
//!
//! ({T}: Add {R} or {G}.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Taiga
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Red)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TAIGA: &str = Card::Taiga;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Taiga pays for red and green spells")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[TAIGA, TAIGA, Card::Plains])
            .hand(P0, &[Card::LightningBolt, Prop::GreenCreature])
            .actions(&[
                ME.has_subtype(TAIGA, Subtype::Mountain, true),
                ME.has_subtype(TAIGA, Subtype::Forest, true),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(TAIGA, 2),
            ]),
        Scenario::new("Misty Rainforest can find Taiga as a Forest")
            .interaction(&[Card::MistyRainforest])
            .battlefield(P0, &[Card::MistyRainforest])
            .library(P0, &[TAIGA, Card::Mountain])
            .actions(&[
                ME.activates(Card::MistyRainforest, 0),
                Resolve,
                ME.picks_up_to(TAIGA),
                ME.controls(TAIGA, 1),
                ME.has(Zone::Library, Card::Mountain, 1),
            ]),
        Scenario::new("Wooded Foothills can find Taiga")
            .interaction(&[Card::WoodedFoothills])
            .battlefield(P0, &[Card::WoodedFoothills])
            .library(P0, &[TAIGA, Card::Forest])
            .actions(&[
                ME.activates(Card::WoodedFoothills, 0),
                Resolve,
                ME.picks_up_to(TAIGA),
                ME.controls(TAIGA, 1),
            ]),
        Scenario::new("Wasteland can destroy Taiga")
            .interaction(&[Card::Wasteland])
            .battlefield(P0, &[Card::Wasteland])
            .battlefield(P1, &[TAIGA, Card::Forest])
            .actions(&[
                ME.activates(Card::Wasteland, 1),
                ME.targets(TAIGA),
                Resolve,
                THEM.has(Zone::Graveyard, TAIGA, 1),
                THEM.controls(Card::Forest, 1),
            ]),
    ];
}
