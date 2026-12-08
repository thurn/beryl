// Generated from the card store by `just card header`: notes go below the end marker.
//! Windswept Heath
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Forest or Plains card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WindsweptHeath
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Forest),
            Filter::Subtype(Subtype::Plains),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Windswept Heath finds an untapped Plains")
            .battlefield(P0, &[Card::WindsweptHeath])
            .library(P0, &[Card::Forest, Card::Plains, Card::Island])
            .actions(&[
                ME.activates(Card::WindsweptHeath, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, Card::WindsweptHeath, 1),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
                ME.tapped(Card::Plains, 0),
            ]),
        Scenario::new("A tapped Windswept Heath cannot be activated")
            .permanents(P0, &[Permanent::new(Card::WindsweptHeath).tapped()])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
