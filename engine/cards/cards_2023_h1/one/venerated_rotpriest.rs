// Generated from the card store by `just card header`: notes go below the end marker.
//! Venerated Rotpriest {G}
//! Creature — Phyrexian Druid, 1/2
//!
//! Toxic 1 (Players dealt combat damage by this creature also get a poison counter.)
//! Whenever a creature you control becomes the target of a spell, target opponent gets a poison
//! counter.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VeneratedRotpriest
    .abilities(&[
        Ability::toxic(1),
        Ability::triggered(&Trigger::of(
            TriggerEvent::BecomesTargetOfSpell,
            vellum_card::Subject::A(creature_you_control()),
        ))
        .target(&TargetSpec::opponent())
        .effect(&add_player_counters(
            target_player(),
            CounterKind::Poison,
            1,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ROTPRIEST: &str = Card::VeneratedRotpriest;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Your spell targeting your creature gives the opponent a poison counter")
            .interaction(&[Card::GiantGrowth])
            .battlefield(P0, &[ROTPRIEST, Card::Forest])
            .hand(P0, &[Card::GiantGrowth])
            .actions(&[
                ME.casts(Card::GiantGrowth),
                stack(2),
                Resolve,
                THEM.player_counters(CounterKind::Poison, 1),
            ]),
        Scenario::new("An opponent's spell targeting your creature gives them a poison counter")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[ROTPRIEST])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .actions(&[
                THEM.casts(Prop::Removal),
                stack(2),
                Resolve,
                THEM.player_counters(CounterKind::Poison, 1),
            ]),
        Scenario::new("An ability targeting your creature gives no poison counter")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[ROTPRIEST])
            .battlefield(P1, &[Prop::Planeswalker])
            .actions(&[
                THEM.activates(Prop::Planeswalker, 2),
                stack(1),
                Resolve,
                THEM.player_counters(CounterKind::Poison, 0),
            ]),
        // Toxic changes nothing about the damage: 1 life lost and 1 poison counter.
        Scenario::new("Combat damage from toxic 1 gives a poison counter")
            .battlefield(P0, &[ROTPRIEST])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ROTPRIEST),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(19),
                THEM.player_counters(CounterKind::Poison, 1),
            ]),
        Scenario::new("A blocked toxic creature gives no poison counter")
            .battlefield(P0, &[ROTPRIEST])
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ROTPRIEST),
                THEM.chooses(DecisionKind::Blocker, Prop::GreenCreature),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(20),
                THEM.player_counters(CounterKind::Poison, 0),
            ]),
    ];
}
