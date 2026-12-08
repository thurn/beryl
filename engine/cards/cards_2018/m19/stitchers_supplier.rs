// Generated from the card store by `just card header`: notes go below the end marker.
//! Stitcher's Supplier {B}
//! Creature — Zombie, 1/1
//!
//! When this creature enters or dies, mill three cards. (Put the top three cards of your library
//! into your graveyard.)
// End of the generated card header.

use crate::prelude::*;

static MILL_THREE: Effect = mill(you(), 3);

pub static CARD: CardDef = Printed::StitchersSupplier
    .abilities(&[
        when_enters(&MILL_THREE),
        Ability::triggered(&Trigger::DIES)
            .effect(&MILL_THREE)
            .in_paragraph_before(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SUPPLIER: &str = Card::StitchersSupplier;
    const LIBRARY: &[&str] = &[Card::Forest, Card::Forest, Card::Forest, Card::Island];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Stitcher's Supplier mills three cards when it enters")
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[SUPPLIER])
            .library(P0, LIBRARY)
            .actions(&[
                ME.casts(SUPPLIER),
                Resolve,
                ME.has(Zone::Graveyard, Card::Forest, 0),
                Resolve,
                ME.has(Zone::Graveyard, Card::Forest, 3),
                ME.has(Zone::Library, Card::Island, 1),
            ]),
        Scenario::new("Stitcher's Supplier mills when it dies in combat")
            .at(2, P1, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[SUPPLIER])
            .battlefield(P1, &[Prop::GreenCreature])
            .library(P0, LIBRARY)
            .actions(&[
                THEM.attacks_with(Prop::GreenCreature),
                ME.chooses(DecisionKind::Blocker, SUPPLIER),
                advance_to(2, TurnStep::EndOfCombat),
                ME.has(Zone::Graveyard, SUPPLIER, 1),
                ME.has(Zone::Graveyard, Card::Forest, 3),
            ]),
        Scenario::new("Sacrificing Stitcher's Supplier mills before Village Rites draws")
            .interaction(&[Card::VillageRites])
            .battlefield(P0, &[SUPPLIER, Card::Swamp])
            .hand(P0, &[Card::VillageRites])
            .library(P0, LIBRARY)
            .actions(&[
                ME.casts(Card::VillageRites),
                Resolve,
                ME.has(Zone::Graveyard, SUPPLIER, 1),
                ME.has(Zone::Graveyard, Card::Forest, 3),
                ME.has(Zone::Library, Card::Island, 1),
            ]),
        Scenario::new(
            "Stitcher's Supplier mills the entire library when it holds fewer than three cards",
        )
        .battlefield(P0, &[Card::Swamp])
        .hand(P0, &[SUPPLIER])
        .library(P0, &[Card::Forest, Card::Island])
        .actions(&[
            ME.casts(SUPPLIER),
            Resolve,
            Resolve,
            ME.has(Zone::Graveyard, Card::Forest, 1),
            ME.has(Zone::Graveyard, Card::Island, 1),
        ]),
    ];
}
