// Generated from the card store by `just card header`: notes go below the end marker.
//! Stigma Lasher {R}{R}
//! Creature — Elemental Shaman, 2/2
//!
//! Wither (This deals damage to creatures in the form of -1/-1 counters.)
//! Whenever this creature deals damage to a player, that player can't gain life for the rest of the
//! game.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::StigmaLasher
    .keywords(Keywords::WITHER)
    .abilities(&[Ability::triggered(&Trigger::DEALS_DAMAGE_TO_A_PLAYER)
        .effect(&cant_gain_life(Players::ThatPlayer, Duration::Indefinite))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LASHER: &str = Card::StigmaLasher;

    pub const SCENARIOS: &[Scenario] = &[
        // Ruling: spells that would gain the player life still resolve with no gain, and the
        // effect lasts even though Stigma Lasher has left the battlefield.
        Scenario::new("Stigma Lasher's damage stops life gain after it has left the battlefield")
            .interaction(&[Card::SwordsToPlowshares])
            .battlefield(P0, &[LASHER, Card::Plains])
            .hand(P0, &[Card::SwordsToPlowshares])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(LASHER),
                ME.passes(),
                THEM.answers(DecisionKind::Blocker, Pick::Done),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                THEM.life(18),
                ME.casts(Card::SwordsToPlowshares),
                ME.targets(LASHER),
                Resolve,
                ME.has(Zone::Exile, LASHER, 1),
                ME.has(Zone::Battlefield, LASHER, 0),
                THEM.life(18),
            ]),
        // Wither: a blocked creature is dealt damage as -1/-1 counters.
        Scenario::new("Stigma Lasher blocked by Craw Wurm puts two -1/-1 counters on it")
            .interaction(&[Card::CrawWurm])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[LASHER])
            .battlefield(P1, &[Card::CrawWurm])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(LASHER),
                THEM.chooses(DecisionKind::Blocker, Card::CrawWurm),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.counters(Card::CrawWurm, CounterKind::MinusOne, 2),
                THEM.life(20),
            ]),
    ];
}
