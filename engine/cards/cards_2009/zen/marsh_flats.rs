// Generated from the card store by `just card header`: notes go below the end marker.
//! Marsh Flats
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Plains or Swamp card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MarshFlats
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Plains),
            Filter::Subtype(Subtype::Swamp),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const fn search_library(name: &'static str) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, &[Card::MarshFlats])
            .library(
                P0,
                &[Card::Plains, Card::Swamp, Prop::NonbasicLand, Card::Forest],
            )
    }

    const ACTIVATE: Action = ME.activates(Card::MarshFlats, 0);

    pub const SCENARIOS: &[Scenario] = &[
        search_library("Marsh Flats finds a basic Plains").actions(&[
            ACTIVATE,
            ME.life(19),
            ME.has(Zone::Graveyard, Card::MarshFlats, 1),
            Resolve,
            ME.deciding(DecisionKind::ChooseUpTo, 4),
            ME.picks_up_to(Card::Plains),
            ME.controls(Card::Plains, 1),
            ME.has_cards(Zone::Library, 3),
        ]),
        search_library("Marsh Flats finds a basic Swamp").actions(&[
            ACTIVATE,
            Resolve,
            ME.picks_up_to(Card::Swamp),
            ME.controls(Card::Swamp, 1),
        ]),
        search_library("Marsh Flats finds a dual land").actions(&[
            ACTIVATE,
            Resolve,
            ME.picks_up_to(Prop::NonbasicLand),
            ME.controls(Prop::NonbasicLand, 1),
        ]),
        search_library("Marsh Flats can fail to find matching lands").actions(&[
            ACTIVATE,
            Resolve,
            ME.done_picking(),
            ME.life(19),
            ME.has(Zone::Graveyard, Card::MarshFlats, 1),
            ME.has_cards(Zone::Library, 4),
        ]),
        Scenario::new("A tapped Marsh Flats cannot be activated")
            .permanents(P0, &[Permanent::new(Card::MarshFlats).tapped()])
            .hand(P0, &[Card::Forest])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
