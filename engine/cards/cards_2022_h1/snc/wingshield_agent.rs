// Generated from the card store by `just card header`: notes go below the end marker.
//! Wingshield Agent {2}{U}
//! Creature — Human Soldier, 2/3
//!
//! This creature enters with a shield counter on it. (If it would be dealt damage or destroyed,
//! remove a shield counter from it instead.)
//! Whenever this creature attacks, up to one other target creature gains flying until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WingshieldAgent
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Shield,
            &Amount::Fixed(1),
        )),
        Ability::triggered(&Trigger::ATTACKS)
            .target(&TargetSpec::up_to_one(TargetKind::Permanent, creature()).other())
            .effect(&modify(
                target(),
                &[Modification::AddKeywords(Keywords::FLYING)],
                Duration::EndOfTurn,
            )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const AGENT: &str = Card::WingshieldAgent;

    pub const SCENARIOS: &[Scenario] = &[
        // The attack trigger targets another creature, never the Agent.
        Scenario::new("Wingshield Agent gives another attacking creature flying")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[AGENT, Prop::GreenCreature])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(AGENT),
                ME.attacks_with(Prop::GreenCreature),
                ME.target_count(1),
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.passes(),
                // Only the Agent can be blocked: the other attacker now flies.
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(18),
            ]),
        // "Up to one": the trigger may choose no target.
        Scenario::new("Wingshield Agent's attack trigger may choose no target")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[AGENT, Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(AGENT),
                ME.done_attacking(),
                ME.target_count(0),
                Resolve,
                ME.attacking(AGENT, 1),
            ]),
        // Wither damage is damage, so the shield counter prevents it and loses one counter.
        Scenario::new("Wingshield Agent blocked by Stigma Lasher takes no -1/-1 counters")
            .interaction(&[Card::StigmaLasher])
            .at(2, P1, TurnStep::PrecombatMain)
            .permanents(
                P0,
                &[Permanent::new(AGENT).counters(CounterKind::Shield, 1)],
            )
            .battlefield(P1, &[Card::StigmaLasher])
            .actions(&[
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Card::StigmaLasher),
                ME.chooses(DecisionKind::Blocker, AGENT),
                advance_to(2, TurnStep::EndOfCombat),
                ME.counters(AGENT, CounterKind::MinusOne, 0),
                ME.counters(AGENT, CounterKind::Shield, 0),
                ME.has(Zone::Battlefield, AGENT, 1),
            ]),
    ];
}
