// Generated from the card store by `just card header`: notes go below the end marker.
//! Arid Mesa
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Mountain or Plains card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AridMesa
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Mountain),
            Filter::Subtype(Subtype::Plains),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Arid Mesa finds Scrubland as a Plains")
            .interaction(&[Card::Scrubland])
            .battlefield(P0, &[Card::AridMesa])
            .library(P0, &[Card::Scrubland, Card::Forest])
            .actions(&[
                ME.activates(Card::AridMesa, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, Card::AridMesa, 1),
                Resolve,
                ME.picks_up_to(Card::Scrubland),
                ME.controls(Card::Scrubland, 1),
                ME.tapped(Card::Scrubland, 0),
            ]),
        Scenario::new("Arid Mesa finds a Mountain")
            .battlefield(P0, &[Card::AridMesa])
            .library(P0, &[Card::Mountain, Card::Forest])
            .actions(&[
                ME.activates(Card::AridMesa, 0),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.controls(Card::Mountain, 1),
            ]),
        Scenario::new("A tapped Arid Mesa cannot be activated")
            .permanents(P0, &[Permanent::new(Card::AridMesa).tapped()])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
