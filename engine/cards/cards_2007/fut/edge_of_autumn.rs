// Generated from the card store by `just card header`: notes go below the end marker.
//! Edge of Autumn {1}{G}
//! Sorcery
//!
//! If you control four or fewer lands, search your library for a basic land card, put it onto the
//! battlefield tapped, then shuffle.
//! Cycling—Sacrifice a land. (Sacrifice a land, Discard this card: Draw a card.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EdgeOfAutumn
    .abilities(&[
        Ability::spell().effect(&if_then(
            Condition::Compare(
                Amount::Count(&permanents(Filter::All(&[land(), yours()]))),
                Comparison::AtMost,
                Amount::Fixed(4),
            ),
            &search(
                you(),
                Filter::All(&[Filter::Supertypes(Supertypes::BASIC), land()]),
                Found::OntoBattlefieldTapped,
            ),
        )),
        Ability::cycling_cost(Cost::of_parts(&[
            CostPart::sacrifice(land()),
            CostPart::DISCARD,
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Edge of Autumn finds a tapped basic land with four lands")
            .battlefield(P0, &[Card::Forest; 4])
            .battlefield(P1, &[Card::Island])
            .hand(P0, &[Card::EdgeOfAutumn])
            .library(P0, &[Prop::NonbasicLand, Card::Plains, Card::Mountain])
            .actions(&[
                ME.casts(Card::EdgeOfAutumn),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 3),
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
                ME.tapped(Card::Plains, 1),
                ME.has_cards(Zone::Library, 2),
            ]),
        Scenario::new("Edge of Autumn leaves the library alone with five lands")
            .battlefield(P0, &[Card::Forest; 5])
            .hand(P0, &[Card::EdgeOfAutumn])
            .library(
                P0,
                &[Card::Plains, Card::Island, Card::Swamp, Card::Mountain],
            )
            .actions(&[
                ME.casts(Card::EdgeOfAutumn),
                Resolve,
                ME.has_cards(Zone::Battlefield, 5),
                ME.library_top(&[Card::Plains, Card::Island, Card::Swamp, Card::Mountain]),
            ]),
        Scenario::new("Edge of Autumn sacrifices a land to cycle during upkeep")
            .at(1, P0, TurnStep::Upkeep)
            .battlefield(P0, &[Card::Forest, Card::Plains])
            .battlefield(P1, &[Card::Swamp])
            .hand(P0, &[Card::EdgeOfAutumn])
            .library(P0, &[Card::Mountain])
            .actions(&[
                ME.activates(Card::EdgeOfAutumn, 1),
                ME.deciding(DecisionKind::ChooseObject, 2),
                ME.picks(Card::Plains),
                stack(1),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has(Zone::Graveyard, Card::EdgeOfAutumn, 1),
                ME.has_cards(Zone::Hand, 0),
                Resolve,
                ME.has(Zone::Hand, Card::Mountain, 1),
            ]),
        Scenario::new("Edge of Autumn cannot cycle without a land to sacrifice")
            .battlefield(P1, &[Card::Forest])
            .hand(P0, &[Card::EdgeOfAutumn, Card::Island])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
