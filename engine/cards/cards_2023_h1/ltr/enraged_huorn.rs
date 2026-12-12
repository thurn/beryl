// Generated from the card store by `just card header`: notes go below the end marker.
//! Enraged Huorn {4}{G}
//! Creature — Treefolk, 4/5
//!
//! Trample
//! When this creature enters, the Ring tempts you.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EnragedHuorn
    .keywords(Keywords::TRAMPLE)
    .abilities(&[when_enters(&ring_tempts(you()))])
    .card()
    .creating(&crate::designations::RING_LEVELS);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HUORN: &str = Card::EnragedHuorn;
    const WURM: &str = Card::CrawWurm;

    pub const SCENARIOS: &[Scenario] = &[
        // The Ring's first temptation gives its player the emblem, and the only creature they
        // control becomes their Ring-bearer.
        Scenario::new("Enraged Huorn's temptation gives the Ring and makes it the Ring-bearer")
            .battlefield(P0, &[Card::Forest; 5])
            .hand(P0, &[HUORN])
            .actions(&[
                ME.casts(HUORN),
                Resolve,
                Resolve,
                ME.ring_level(1),
                ME.ring_bearer(Some(HUORN)),
            ]),
        // "Your Ring-bearer ... can't be blocked by creatures with greater power": the 6/4
        // can't block the 4/5, and the 3/3 can.
        Scenario::new("A creature with greater power can't block the Ring-bearer Enraged Huorn")
            .battlefield(P0, &[HUORN])
            .ring_level(P0, 1)
            .ring_bearer(P0, HUORN)
            .battlefield(P1, &[WURM, Card::HillGiant])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(HUORN),
                Action::assert(Assertion::Decision {
                    player: P1,
                    kind: DecisionKind::Blocker,
                    candidates: 2,
                }),
                Action::choose(P1, DecisionKind::Blocker, Card::HillGiant),
            ]),
        // The second temptation gives the emblem its loot ability, and the player keeps their
        // Ring-bearer, which loots as it attacks.
        Scenario::new("A second temptation makes the Ring-bearer loot as it attacks")
            .battlefield(
                P0,
                &[
                    WURM,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .ring_level(P0, 1)
            .ring_bearer(P0, WURM)
            .hand(P0, &[HUORN])
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(HUORN),
                Resolve,
                Resolve,
                Action::choose(P0, DecisionKind::ChooseObject, WURM),
                ME.ring_level(2),
                ME.ring_bearer(Some(WURM)),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(WURM),
                // The card drawn is the only one in hand, so it is the one discarded.
                Resolve,
                ME.has(Zone::Graveyard, Card::Island, 1),
                ME.has(Zone::Hand, Card::Island, 0),
            ]),
        // At three temptations, a creature blocking the Ring-bearer is sacrificed at end of
        // combat. The Hill Giant bears the Ring, so no trample damage is assigned, and the
        // 1/4 blocking it survives its 3 damage, so only the Ring takes it.
        Scenario::new("The Ring makes the creature blocking its Ring-bearer be sacrificed")
            .battlefield(P0, &[Card::HillGiant, HUORN])
            .ring_level(P0, 3)
            .ring_bearer(P0, Card::HillGiant)
            .battlefield(P1, &[Card::HornedTurtle])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::HillGiant),
                ME.done_attacking(),
                Action::choose(P1, DecisionKind::Blocker, Card::HornedTurtle),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.has(Zone::Graveyard, Card::HornedTurtle, 1),
                ME.has(Zone::Graveyard, Card::HillGiant, 0),
            ]),
        // At four temptations, the Ring-bearer's combat damage to a player makes each opponent
        // lose 3 life as well.
        Scenario::new("The Ring makes each opponent lose 3 life as its Ring-bearer connects")
            .battlefield(P0, &[HUORN])
            .ring_level(P0, 4)
            .ring_bearer(P0, HUORN)
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(HUORN),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(13),
            ]),
    ];
}
