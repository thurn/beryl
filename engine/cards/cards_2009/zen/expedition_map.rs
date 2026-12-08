// Generated from the card store by `just card header`: notes go below the end marker.
//! Expedition Map {1}
//! Artifact
//!
//! {2}, {T}, Sacrifice this artifact: Search your library for a land card, reveal it, put it into
//! your hand, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ExpeditionMap
    .abilities(&[Ability::activated(Cost::of(
        ManaCost::generic(2),
        &[CostPart::TAP, CostPart::SACRIFICE],
    ))
    .effect(&search(you(), land(), Found::RevealToHand))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MAP: &str = Card::ExpeditionMap;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Expedition Map can find a nonbasic land")
            .interaction(&[Card::ThespiansStage])
            .battlefield(P0, &[MAP, Card::Island, Card::Island])
            .library(P0, &[Card::ThespiansStage, Card::Plains, Prop::Vanilla])
            .actions(&[
                ME.activates(MAP, 0),
                ME.tapped(Card::Island, 2),
                ME.has(Zone::Graveyard, MAP, 1),
                Resolve,
                ME.picks_up_to(Card::ThespiansStage),
                ME.has(Zone::Hand, Card::ThespiansStage, 1),
                ME.controls(Card::ThespiansStage, 0),
            ]),
        Scenario::new("A tapped Expedition Map cannot be activated")
            .permanents(P0, &[Permanent::new(MAP).tapped()])
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Expedition Map can fail to find a land")
            .battlefield(P0, &[MAP, Card::Island, Card::Island])
            .library(P0, &[Card::Plains, Card::Island, Prop::Vanilla])
            .actions(&[
                ME.activates(MAP, 0),
                Resolve,
                ME.done_picking(),
                ME.has_cards(Zone::Library, 3),
                ME.has_cards(Zone::Hand, 0),
            ]),
    ];
}
