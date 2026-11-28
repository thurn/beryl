// Generated from the card store by `just card header`: notes go below the end marker.
//! Mana Reflection {4}{G}{G}
//! Enchantment
//!
//! If you tap a permanent for mana, it produces twice as much of that mana instead.
// End of the generated card header.

use crate::prelude::*;

static DOUBLE_MANA: ManaChange = ManaChange::Multiplies {
    tapped: Filter::Any,
    by: 2,
};

pub static CARD: CardDef = Printed::ManaReflection
    .abilities(&[Ability::mana_change(&DOUBLE_MANA)])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // Under Mana Reflection every land is a source the mana solver's plain classes cannot
        // describe. Lands of one card once made one such source each, so seventeen of them
        // were more than a payment holds in any layout and the game stalled.
        Scenario::new("Mana Reflection with seventeen lands of seven cards")
            .interaction(&[Card::SkycloudExpanse])
            .battlefield(
                P0,
                &[
                    Card::ManaReflection,
                    Card::SkycloudExpanse,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::SnowCoveredIsland,
                    Card::SnowCoveredIsland,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                ],
            )
            .hand(P0, &[Card::Island])
            .library(P0, &[Card::Island; 7])
            .actions(&[ME.plays(Card::Island), ME.controls(Card::Island, 3)]),
        // Mana Reflection doubles Cavern of Souls' restricted mana, and the restriction and
        // rider apply to all of it: both {W} of {W}{W} pay for the Elemental Flickerwisp, which
        // then can't be countered.
        Scenario::new("Mana Reflection doubles Cavern of Souls' restricted mana")
            .interaction(&[Card::CavernOfSouls, Card::Flickerwisp, Card::Counterspell])
            .battlefield(P0, &[Card::ManaReflection, Card::Island])
            .hand(P0, &[Card::CavernOfSouls, Card::Flickerwisp])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::Counterspell])
            .library(P0, &[Card::Island; 7])
            .library(P1, &[Card::Island; 7])
            .actions(&[
                ME.plays(Card::CavernOfSouls),
                ME.chooses_named("Elemental"),
                ME.casts(Card::Flickerwisp),
                THEM.casts(Card::Counterspell),
                Resolve,
                Resolve,
                ME.controls(Card::Flickerwisp, 1),
            ]),
        // An ability that doesn't tap its source for mana isn't doubled (CR 106.12b reads "If a
        // player taps a permanent for mana"): the Ironworks' {C}{C} stays {C}{C}.
        Scenario::new("Mana Reflection does not double mana made without tapping")
            .interaction(&[Card::KrarkClanIronworks])
            .battlefield(
                P0,
                &[
                    Card::ManaReflection,
                    Card::KrarkClanIronworks,
                    Prop::ColorlessCreature,
                ],
            )
            .actions(&[
                ME.activates(Card::KrarkClanIronworks, 0),
                ME.picks(Prop::ColorlessCreature),
                ME.mana(ManaColor::Colorless, 2),
            ]),
    ];
}
