// Generated from the card store by `just card header`: notes go below the end marker.
//! Woodfall Primus {5}{G}{G}{G}
//! Creature — Treefolk Shaman, 6/6
//!
//! Trample
//! When this creature enters, destroy target noncreature permanent.
//! Persist (When this creature dies, if it had no -1/-1 counters on it, return it to the
//! battlefield under its owner's control with a -1/-1 counter on it.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WoodfallPrimus
    .keywords(Keywords::TRAMPLE)
    .abilities(&[
        when_enters(&destroy(target())).target(&TargetSpec::permanent(noncreature())),
        Ability::persist(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    // CR 702.79a returns the creature with a -1/-1 counter, as a new object (CR 400.7), so its
    // enters trigger happens again; with the counter it does not return a second time.
    pub const SCENARIOS: &[Scenario] = &[Scenario::new(
        "Persist returns Woodfall Primus once and its enters trigger destroys again",
    )
    .interaction(&[Card::Damn])
    .battlefield(
        P0,
        &[
            Card::Swamp,
            Card::Swamp,
            Card::Swamp,
            Card::Swamp,
            Card::WoodfallPrimus,
        ],
    )
    .battlefield(P1, &[Prop::Artifact])
    .hand(P0, &[Card::Damn, Card::Damn])
    .actions(&[
        ME.casts(Card::Damn),
        Resolve,
        ME.has(Zone::Graveyard, Card::WoodfallPrimus, 1),
        Resolve,
        ME.controls(Card::WoodfallPrimus, 1),
        ME.counters(Card::WoodfallPrimus, CounterKind::MinusOne, 1),
        ME.pt(Card::WoodfallPrimus, 5, 5),
        ME.targets(Prop::Artifact),
        Resolve,
        THEM.controls(Prop::Artifact, 0),
        ME.casts(Card::Damn),
        Resolve,
        ME.has(Zone::Graveyard, Card::WoodfallPrimus, 1),
        ME.controls(Card::WoodfallPrimus, 0),
    ])];
}
