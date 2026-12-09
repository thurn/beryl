// Generated from the card store by `just card header`: notes go below the end marker.
//! Bloated Contaminator {2}{G}
//! Creature — Phyrexian Beast, 4/4
//!
//! Trample
//! Toxic 1 (Players dealt combat damage by this creature also get a poison counter.)
//! Whenever this creature deals combat damage to a player, proliferate. (Choose any number of
//! permanents and/or players, then give each another counter of each kind already there.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BloatedContaminator
    .keywords(Keywords::TRAMPLE)
    .abilities(&[
        Ability::toxic(1),
        Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER).effect(&Effect::Proliferate),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CONTAMINATOR: &str = Card::BloatedContaminator;
    const LIONS: &str = Card::SavannahLions;

    pub const SCENARIOS: &[Scenario] = &[
        // Only its own combat damage proliferates: another attacker's hit asks nothing, and
        // the opponent keeps the one poison counter they had.
        Scenario::new("Another creature's combat damage does not proliferate")
            .permanents(P0, &[Permanent::new(CONTAMINATOR), Permanent::new(LIONS)])
            .player_counters(
                P1,
                &[Counters {
                    kind: CounterKind::Poison,
                    count: 1,
                }],
            )
            .library(P0, &[Card::Island])
            .library(P1, &[Card::Island])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                Action::pass(P0),
                Action::choose(P0, DecisionKind::Attacker, LIONS),
                ME.answers(DecisionKind::Attacker, Pick::Done),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(18),
                THEM.player_counters(CounterKind::Poison, 1),
            ]),
    ];
}
