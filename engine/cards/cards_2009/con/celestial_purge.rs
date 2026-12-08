// Generated from the card store by `just card header`: notes go below the end marker.
//! Celestial Purge {1}{W}
//! Instant
//!
//! Exile target black or red permanent.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CelestialPurge
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::Colors(
            Colors::BLACK.union(Colors::RED),
        )))
        .effect(&exile(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PURGE: &str = Card::CelestialPurge;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Celestial Purge exiles a black permanent")
            .interaction(&[Card::OrcishBowmasters])
            .battlefield(P0, &[Card::Plains; 2])
            .battlefield(P1, &[Card::OrcishBowmasters])
            .hand(P0, &[PURGE])
            .actions(&[
                ME.casts(PURGE),
                Resolve,
                THEM.has(Zone::Exile, Card::OrcishBowmasters, 1),
            ]),
        Scenario::new("Celestial Purge exiles a red enchantment")
            .interaction(&[Card::BloodMoon])
            .battlefield(P0, &[Card::Plains; 2])
            .battlefield(P1, &[Card::BloodMoon])
            .hand(P0, &[PURGE])
            .actions(&[
                ME.casts(PURGE),
                Resolve,
                THEM.has(Zone::Exile, Card::BloodMoon, 1),
            ]),
        Scenario::new(
            "Celestial Purge cannot target other colors or basic lands that make black or red mana",
        )
        .battlefield(P0, &[Card::Plains; 2])
        .battlefield(
            P1,
            &[
                Prop::Flier,
                Prop::Vanilla,
                Prop::GreenCreature,
                Card::Swamp,
                Card::Mountain,
            ],
        )
        .hand(P0, &[PURGE, Card::Plains])
        .actions(&[Action::assert(Assertion::CastAvailable {
            player: P0,
            zone: Zone::Hand,
            card: PURGE,
            available: false,
        })]),
    ];
}
