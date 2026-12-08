// Generated from the card store by `just card header`: notes go below the end marker.
//! Lotus Petal {0}
//! Artifact
//!
//! {T}, Sacrifice this artifact: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LotusPetal
    .abilities(&[Ability::mana(tap_and_sacrifice(), ManaSet::any_color(1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PETAL: &str = Card::LotusPetal;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Lotus Petal costs zero mana and pays for a white spell")
            .hand(P0, &[PETAL, Prop::Artifact])
            .actions(&[
                ME.casts(PETAL),
                Resolve,
                ME.controls(PETAL, 1),
                ME.tapped(PETAL, 0),
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                ME.controls(PETAL, 0),
                ME.has(Zone::Graveyard, PETAL, 1),
            ]),
        Scenario::new("A tapped Lotus Petal cannot pay for a spell")
            .permanents(P0, &[Permanent::new(PETAL).tapped()])
            .hand(P0, &[Card::Island, Prop::Artifact])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.plays(Card::Island),
                ME.has(Zone::Hand, Prop::Artifact, 1),
                ME.tapped(PETAL, 1),
            ]),
    ];
}
