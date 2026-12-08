// Generated from the card store by `just card header`: notes go below the end marker.
//! Flow State {1}{U}
//! Sorcery
//!
//! Look at the top three cards of your library. Put one of them into your hand and the rest on the
//! bottom of your library in any order. If there is an instant card and a sorcery card in your
//! graveyard, instead put two of them into your hand and the rest on the bottom of your library in
//! any order.
// End of the generated card header.

use crate::prelude::*;

const INSTANTS: Objects = cards_in(Zone::Graveyard, &you(), Filter::Types(Types::INSTANT));
const SORCERIES: Objects = cards_in(Zone::Graveyard, &you(), Filter::Types(Types::SORCERY));
const INSTANT_AND_SORCERY_IN_GRAVEYARD: Condition = Condition::All(&[
    Condition::Compare(
        Amount::Count(&INSTANTS),
        Comparison::AtLeast,
        Amount::Fixed(1),
    ),
    Condition::Compare(
        Amount::Count(&SORCERIES),
        Comparison::AtLeast,
        Amount::Fixed(1),
    ),
]);

pub static CARD: CardDef = Printed::FlowState
    .abilities(&[Ability::spell().effect(&dig(
        you(),
        3,
        Taken::PutIf {
            base: 1,
            condition: &INSTANT_AND_SORCERY_IN_GRAVEYARD,
            instead: 2,
        },
        LibraryOrder::Any,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BOTH_TYPES: &[&str] = &[Prop::Instant, Prop::Sorcery];
    const LIBRARY: &[&str] = &[Card::Island, Card::Plains, Card::Mountain, Card::Swamp];
    const TAKE_ONE: &[Action] = &[
        ME.casts(Card::FlowState),
        Resolve,
        ME.picks(Card::Mountain),
        ME.picks(Card::Plains),
        ME.has_cards(Zone::Hand, 1),
        ME.has(Zone::Hand, Card::Mountain, 1),
        ME.library_top(&[Card::Swamp, Card::Plains, Card::Island]),
    ];

    const fn setup(title: &'static str, graveyard: &'static [&'static str]) -> Scenario {
        Scenario::new(title)
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[Card::FlowState])
            .graveyard(P0, graveyard)
            .library(P0, LIBRARY)
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup("Flow State takes one with an empty graveyard", &[])
            .graveyard(P1, BOTH_TYPES)
            .actions(TAKE_ONE),
        setup(
            "Flow State takes one with only an instant",
            &[Prop::Instant],
        )
        .actions(TAKE_ONE),
        setup("Flow State takes one with only a sorcery", &[Prop::Sorcery]).actions(TAKE_ONE),
        setup(
            "Flow State takes two with an instant and a sorcery",
            BOTH_TYPES,
        )
        .actions(&[
            ME.casts(Card::FlowState),
            Resolve,
            ME.picks(Card::Mountain),
            ME.picks(Card::Plains),
            ME.has_cards(Zone::Hand, 2),
            ME.has(Zone::Hand, Card::Mountain, 1),
            ME.has(Zone::Hand, Card::Plains, 1),
            ME.library_top(&[Card::Swamp, Card::Island]),
        ]),
        setup(
            "Flow State takes the last two cards with both types",
            BOTH_TYPES,
        )
        .library(P0, &[Card::Island, Card::Plains])
        .actions(&[
            ME.casts(Card::FlowState),
            Resolve,
            ME.has(Zone::Hand, Card::Island, 1),
            ME.has(Zone::Hand, Card::Plains, 1),
            ME.has_cards(Zone::Library, 0),
        ]),
        setup("Flow State takes the last card with both types", BOTH_TYPES)
            .library(P0, &[Card::Island])
            .actions(&[
                ME.casts(Card::FlowState),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                ME.has_cards(Zone::Library, 0),
            ]),
    ];
}
