// Generated from the card store by `just card header`: notes go below the end marker.
//! Gaea's Cradle
//! Legendary Land
//!
//! {T}: Add {G} for each creature you control.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GaeasCradle
    .abilities(&[Ability::mana_of(
        Cost::TAP,
        &[Term::counted(
            ManaColor::Green,
            Amount::Count(&permanents(creature_you_control())),
        )],
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Gaea's Cradle can tap for zero mana")
            .battlefield(P0, &[Card::GaeasCradle, Card::Island])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.activates(Card::GaeasCradle, 0),
                ME.tapped(Card::GaeasCradle, 1),
                ME.mana(ManaColor::Green, 0),
            ]),
        Scenario::new("Gaea's Cradle counts Dryad Arbor when paying for a spell")
            .interaction(&[Card::DryadArbor])
            .battlefield(P0, &[Card::GaeasCradle, Prop::Vanilla])
            .permanents(P0, &[Permanent::new(Card::DryadArbor).tapped()])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[Prop::GreenCreature])
            .actions(&[
                ME.casts(Prop::GreenCreature),
                ME.tapped(Card::GaeasCradle, 1),
                ME.mana(ManaColor::Green, 0),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
            ]),
    ];
}
