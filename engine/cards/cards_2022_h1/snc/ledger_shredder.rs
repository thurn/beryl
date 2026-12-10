// Generated from the card store by `just card header`: notes go below the end marker.
//! Ledger Shredder {1}{U}
//! Creature — Bird Advisor, 1/3
//!
//! Flying
//! Whenever a player casts their second spell each turn, this creature connives. (Draw a card, then
//! discard a card. If you discarded a nonland card, put a +1/+1 counter on this creature.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LedgerShredder
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::triggered(
        &Trigger::casts(each_player(), Filter::Any).numbered(CastNumber::ByCaster(2)),
    )
    .effect(&connives(this()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHREDDER: &str = Card::LedgerShredder;
    const BOLT: &str = Card::LightningBolt;

    pub const SCENARIOS: &[Scenario] = &[
        // Ledger Shredder counts each player's spells apart, and a spell cast before it
        // entered counts.
        Scenario::new("Ledger Shredder connives for its controller's second spell after itself")
            .interaction(&[BOLT])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Mountain])
            .hand(P0, &[SHREDDER, BOLT])
            .library(P0, &[Card::Island, Card::Island])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[BOLT])
            .library(P1, &[Card::Island])
            .actions(&[
                ME.casts(SHREDDER),
                Resolve,
                ME.passes(),
                // The opponent's first spell is the second of the turn: no connive.
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                ME.casts(BOLT),
                ME.targets_player(THEM),
                Resolve,
                ME.has(Zone::Graveyard, Card::Island, 1),
                ME.counters(SHREDDER, CounterKind::PlusOne, 0),
                Resolve,
                THEM.life(17),
            ]),
        // A Ledger Shredder that has left the battlefield still connives, and its controller
        // still draws and discards; no counter is put on anything.
        Scenario::new("a Ledger Shredder that died before its trigger resolved still connives")
            .interaction(&[BOLT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SHREDDER])
            .hand(P0, &[Prop::Vanilla])
            .library(P0, &[Card::Island, Card::Island])
            .battlefield(P1, &[Card::Mountain, Card::Mountain, Card::Mountain])
            .hand(P1, &[BOLT, BOLT, BOLT])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                Resolve,
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                THEM.casts(BOLT),
                THEM.targets(SHREDDER),
                Resolve,
                ME.has(Zone::Graveyard, SHREDDER, 1),
                Resolve,
                ME.picks(Prop::Vanilla),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Hand, Card::Island, 1),
                Resolve,
                ME.life(14),
            ]),
    ];
}
