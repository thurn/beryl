// Generated from the card store by `just card header`: notes go below the end marker.
//! Chromatic Star {1}
//! Artifact
//!
//! {1}, {T}, Sacrifice this artifact: Add one mana of any color.
//! When this artifact is put into a graveyard from the battlefield, draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ChromaticStar
    .abilities(&[
        Ability::mana(
            Cost::of(mana("{1}"), &[CostPart::TAP, CostPart::SACRIFICE]),
            ManaSet::any_color(1),
        ),
        Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Chromatic Star draws when sacrificed to Krark-Clan Ironworks")
            .interaction(&[Card::KrarkClanIronworks])
            .battlefield(P0, &[Card::KrarkClanIronworks, Card::ChromaticStar])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Card::ChromaticStar),
                ME.mana(ManaColor::Colorless, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
        Scenario::new("The Star pays for a white spell and its controller draws once")
            .battlefield(P0, &[Card::ChromaticStar, Card::Island])
            .hand(P0, &[Prop::Artifact])
            .library(P0, &[Card::Plains, Card::Forest])
            .library(P1, &[Card::Swamp, Card::Mountain])
            .actions(&[
                ME.casts(Prop::Artifact),
                ME.has(Zone::Graveyard, Card::ChromaticStar, 1),
                stack(2),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                THEM.has_cards(Zone::Hand, 0),
                Resolve,
                ME.controls(Prop::Artifact, 1),
            ]),
    ];
}
