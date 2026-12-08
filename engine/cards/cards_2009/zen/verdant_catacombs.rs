// Generated from the card store by `just card header`: notes go below the end marker.
//! Verdant Catacombs
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Swamp or Forest card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VerdantCatacombs
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Swamp),
            Filter::Subtype(Subtype::Forest),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::VerdantCatacombs;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Verdant Catacombs costs one life and finds a Swamp")
            .battlefield(P0, &[LAND])
            .library(P0, &[Card::Swamp, Card::Forest, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, LAND, 1),
                Resolve,
                ME.picks_up_to(Card::Swamp),
                ME.controls(Card::Swamp, 1),
            ]),
        Scenario::new("A tapped Verdant Catacombs cannot be activated")
            .permanents(P0, &[Permanent::new(LAND).tapped()])
            .hand(P0, &[Card::Mountain])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
