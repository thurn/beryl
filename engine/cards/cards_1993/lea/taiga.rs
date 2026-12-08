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
        Scenario::new("Wooded Foothills can find Taiga and Prismatic Vista cannot")
            .interaction(&[Card::WoodedFoothills, Card::PrismaticVista])
            .battlefield(P0, &[Card::PrismaticVista, Card::WoodedFoothills])
            .library(P0, &[TAIGA, Card::Forest])
            .actions(&[
                ME.activates(Card::PrismaticVista, 0),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 2),
                ME.picks_up_to(Card::Forest),
                ME.activates(Card::WoodedFoothills, 0),
                Resolve,
                ME.picks_up_to(TAIGA),
                ME.controls(TAIGA, 1),
            ]),
    ];
}
