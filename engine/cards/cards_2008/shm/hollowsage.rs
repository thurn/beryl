// Generated from the card store by `just card header`: notes go below the end marker.
//! Hollowsage {3}{B}
//! Creature — Merfolk Wizard, 2/2
//!
//! Whenever this creature becomes untapped, you may have target player discard a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Hollowsage
    .abilities(&[Ability::triggered(&Trigger::BECOMES_UNTAPPED)
        .target(&TargetSpec::player())
        .effect(&may(you(), &discard(target_player(), 1)))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SAGE: &str = Card::Hollowsage;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Hollowsage untapping in its untap step makes the opponent discard")
            .at(2, P1, TurnStep::End)
            .permanents(
                P0,
                &[
                    Permanent::new(SAGE).tapped(),
                    Permanent::new(Prop::Vanilla).tapped(),
                ],
            )
            .hand(P1, &[Card::Island])
            .library(P0, &[Card::Plains, Card::Plains])
            .actions(&[
                ME.targets_player(THEM),
                Resolve,
                ME.yes(),
                THEM.has(Zone::Graveyard, Card::Island, 1),
                stack(0),
                ME.tapped(Prop::Vanilla, 0),
            ]),
        Scenario::new("Hollowsage entering the battlefield untapped does not trigger")
            .battlefield(P0, &[Card::Swamp; 4])
            .hand(P0, &[SAGE])
            .hand(P1, &[Card::Island])
            .actions(&[
                ME.casts(SAGE),
                Resolve,
                ME.controls(SAGE, 1),
                stack(0),
                THEM.has(Zone::Hand, Card::Island, 1),
            ]),
        Scenario::new("Hollowsage untapped by an effect makes the opponent discard")
            .interaction(&[Card::QuirionRanger])
            .battlefield(P0, &[Card::QuirionRanger, Card::Forest])
            .permanents(P0, &[Permanent::new(SAGE).tapped()])
            .hand(P1, &[Card::Island])
            .actions(&[
                ME.activates(Card::QuirionRanger, 0),
                ME.targets(SAGE),
                Resolve,
                ME.tapped(SAGE, 0),
                ME.targets_player(THEM),
                Resolve,
                ME.yes(),
                THEM.has(Zone::Graveyard, Card::Island, 1),
            ]),
    ];
}
