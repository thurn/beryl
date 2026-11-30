// Generated from the card store by `just card header`: notes go below the end marker.
//! Polluted Delta
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Swamp card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PollutedDelta
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Island),
            Filter::Subtype(Subtype::Swamp),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("A tapped Polluted Delta cannot be activated")
            .battlefield(P0, &[Card::PollutedDelta])
            .permanents(P0, &[Permanent::new(Card::PollutedDelta).tapped()])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Polluted Delta finds an Island")
            .battlefield(P0, &[Card::PollutedDelta])
            .library(P0, &[Card::Island, Card::Swamp, Card::Forest])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, Card::PollutedDelta, 1),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.controls(Card::Island, 1),
            ]),
        Scenario::new("Polluted Delta finds nothing")
            .battlefield(P0, &[Card::PollutedDelta])
            .library(P0, &[Card::Island, Card::Swamp])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                Resolve,
                ME.done_picking(),
                ME.controls(Card::Island, 0),
                ME.controls(Card::Swamp, 0),
                ME.life(19),
            ]),
    ];
}
