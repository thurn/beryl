// Generated from the card store by `just card header`: notes go below the end marker.
//! Scalding Tarn
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Mountain card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ScaldingTarn
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Island),
            Filter::Subtype(Subtype::Mountain),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const fn search_library(name: &'static str) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, &[Card::ScaldingTarn])
            .library(
                P0,
                &[
                    Card::Island,
                    Card::Mountain,
                    Prop::NonbasicLand,
                    Card::Forest,
                ],
            )
    }

    const ACTIVATE: Action = ME.activates(Card::ScaldingTarn, 0);

    pub const SCENARIOS: &[Scenario] = &[
        search_library("Scalding Tarn finds a basic Island").actions(&[
            ACTIVATE,
            ME.life(19),
            ME.has(Zone::Graveyard, Card::ScaldingTarn, 1),
            Resolve,
            ME.deciding(DecisionKind::ChooseUpTo, 4),
            ME.picks_up_to(Card::Island),
            ME.controls(Card::Island, 1),
            ME.has_cards(Zone::Library, 3),
        ]),
        search_library("Scalding Tarn finds a basic Mountain").actions(&[
            ACTIVATE,
            Resolve,
            ME.picks_up_to(Card::Mountain),
            ME.controls(Card::Mountain, 1),
        ]),
        search_library("Scalding Tarn finds a dual land").actions(&[
            ACTIVATE,
            Resolve,
            ME.picks_up_to(Prop::NonbasicLand),
            ME.controls(Prop::NonbasicLand, 1),
        ]),
        search_library("Scalding Tarn can fail to find matching lands").actions(&[
            ACTIVATE,
            Resolve,
            ME.done_picking(),
            ME.life(19),
            ME.has(Zone::Graveyard, Card::ScaldingTarn, 1),
            ME.has_cards(Zone::Library, 4),
        ]),
        Scenario::new("A tapped Scalding Tarn cannot be activated")
            .permanents(P0, &[Permanent::new(Card::ScaldingTarn).tapped()])
            .hand(P0, &[Card::Forest])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
