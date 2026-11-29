// Generated from the card store by `just card header`: notes go below the end marker.
//! Mogg Flunkies {1}{R}
//! Creature — Goblin, 3/3
//!
//! This creature can't attack or block alone.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MoggFlunkies
    .abilities(&[Ability::rule_change(&RuleChange {
        players: Players::You,
        what: Governed::Alone {
            attack: true,
            block: true,
            creatures: Objects::This,
        },
        when: When::AsUsual,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 509.1b checks the blocking restriction across the declaration, rather
        // than requiring the creatures to block the same attacker.
        Scenario::new("Mogg Flunkies and another blocker can block different attackers")
            .at(2, P1, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[Card::MoggFlunkies, Prop::Flier])
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature])
            .actions(&[
                THEM.attacks_with(Prop::Vanilla),
                THEM.attacks_with(Prop::GreenCreature),
                ME.chooses(DecisionKind::Blocker, Card::MoggFlunkies),
                ME.chooses(DecisionKind::BlockTarget, Prop::Vanilla),
                ME.chooses(DecisionKind::BlockTarget, Prop::GreenCreature),
                advance_to(2, TurnStep::DeclareBlockers),
                ME.life(20),
            ]),
        // CR 509.1c requires a legal declaration that obeys the most requirements,
        // including a block with another creature when Mogg Flunkies must block.
        Scenario::new("Lure makes Mogg Flunkies block with another creature")
            .interaction(&[Card::Lure])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P1, &[Card::Lure])
            .battlefield(
                P1,
                &[Card::Forest, Card::Forest, Card::Forest, Prop::Vanilla],
            )
            .battlefield(P0, &[Card::MoggFlunkies, Prop::Flier])
            .actions(&[
                THEM.casts(Card::Lure),
                THEM.targets(Prop::Vanilla),
                Resolve,
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                ME.chooses(DecisionKind::Blocker, Card::MoggFlunkies),
                THEM.chooses(DecisionKind::DamageDivision, Prop::Flier),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
            ]),
        // CR 508.1c checks attack restrictions during declaration; an attacker remains
        // attacking after another creature is removed from combat (CR 506.4).
        Scenario::new("Mogg Flunkies keeps attacking after its companion leaves")
            .interaction(&[Card::LightningBolt])
            .hand(P0, &[Card::LightningBolt])
            .battlefield(P0, &[Card::MoggFlunkies, Prop::Vanilla, Card::Mountain])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::MoggFlunkies),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.casts(Card::LightningBolt),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.attacking(Card::MoggFlunkies, 1),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
            ]),
        // CR 508.1c checks the attack restriction across all attackers, regardless of
        // which player or planeswalker each attacks.
        Scenario::new("Mogg Flunkies attacks a player while another attacks a planeswalker")
            .battlefield(P0, &[Card::MoggFlunkies, Prop::Vanilla])
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::MoggFlunkies),
                ME.answers(DecisionKind::AttackTarget, Pick::DefendingPlayer),
                ME.chooses(DecisionKind::AttackTarget, Prop::Planeswalker),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
                THEM.has_loyalty(Prop::Planeswalker, 1),
            ]),
        // CR 508.1c allows a declaration that obeys every attack restriction.
        Scenario::new("two Mogg Flunkies can attack together")
            .battlefield(P0, &[Card::MoggFlunkies, Card::MoggFlunkies])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::MoggFlunkies),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(14),
            ]),
        // CR 508.1c and 509.1b prohibit declarations that violate a restriction.
        Scenario::new("Silent Arbiter prevents Mogg Flunkies from attacking")
            .interaction(&[Card::SilentArbiter])
            .battlefield(P0, &[Card::MoggFlunkies, Prop::Vanilla])
            .battlefield(P1, &[Card::SilentArbiter])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                // Done and the other creature; Mogg Flunkies cannot attack alone.
                ME.deciding(DecisionKind::Attacker, 2),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.attacking(Card::MoggFlunkies, 0),
            ]),
        // CR 509.1b requires every blocking restriction to be obeyed.
        Scenario::new("Silent Arbiter prevents Mogg Flunkies from blocking")
            .interaction(&[Card::SilentArbiter])
            .at(2, P1, TurnStep::BeginningOfCombat)
            .battlefield(P0, &[Card::MoggFlunkies, Prop::Vanilla])
            .battlefield(P1, &[Card::SilentArbiter, Prop::Vanilla])
            .actions(&[
                THEM.attacks_with(Prop::Vanilla),
                // Done and the other creature; Mogg Flunkies cannot block alone.
                ME.deciding(DecisionKind::Blocker, 2),
                ME.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(2, TurnStep::CombatDamage),
                ME.controls(Card::MoggFlunkies, 1),
            ]),
        Scenario::new("Mogg Flunkies can't attack alone")
            .battlefield(P0, &[Card::MoggFlunkies])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(20),
            ]),
        Scenario::new("Mogg Flunkies can't block alone")
            .battlefield(P0, &[Card::MoggFlunkies])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Mountain, Card::Mountain])
            .library(P1, &[Card::Mountain, Card::Mountain])
            .actions(&[
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                advance_to(2, TurnStep::PostcombatMain),
                ME.life(18),
            ]),
    ];
}
