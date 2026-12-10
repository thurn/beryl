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
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Persist returns Woodfall Primus once and its enters trigger destroys again")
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
            ]),
        // CR 702.79a returns the card under its owner's control, so a Primus an opponent stole
        // and then destroyed comes back to its owner.
        Scenario::new("Persist returns a stolen Woodfall Primus under its owner's control")
            .interaction(&[Card::ControlMagic, Card::Damn])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Swamp,
                    Card::Swamp,
                ],
            )
            .permanents(P1, &[Permanent::new(Card::WoodfallPrimus)])
            .hand(P0, &[Card::ControlMagic, Card::Damn])
            .actions(&[
                ME.casts(Card::ControlMagic),
                Resolve,
                ME.controls(Card::WoodfallPrimus, 1),
                ME.casts(Card::Damn),
                Resolve,
                THEM.has(Zone::Graveyard, Card::WoodfallPrimus, 1),
                Resolve,
                THEM.controls(Card::WoodfallPrimus, 1),
                ME.controls(Card::WoodfallPrimus, 0),
                THEM.targets(Card::Swamp),
                Resolve,
                ME.controls(Card::Swamp, 1),
            ]),
    ];
}
