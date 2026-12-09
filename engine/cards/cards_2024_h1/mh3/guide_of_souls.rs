// Generated from the card store by `just card header`: notes go below the end marker.
//! Guide of Souls {W}
//! Creature — Human Cleric, 1/2
//!
//! Whenever another creature you control enters, you gain 1 life and get {E} (an energy counter).
//! Whenever you attack, you may pay {E}{E}{E}. When you do, put two +1/+1 counters and a flying
//! counter on target attacking creature. It becomes an Angel in addition to its other types.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GuideOfSouls
    .abilities(&[
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::Another(creature_you_control()),
        ))
        .effect(&sequence(&[
            gain_life(you(), 1),
            add_player_counters(you(), CounterKind::Energy, 1),
        ])),
        Ability::triggered(&Trigger::attack(Players::You)).effect(&sequence(&[
            may_pay_counters(Players::You, CounterKind::Energy, 3),
            reflexive(Condition::Did, 2),
        ])),
        Ability::triggered(&Trigger::REFLEXIVE)
            .target(&TargetSpec::permanent(Filter::All(&[
                creature(),
                Filter::Attacking,
            ])))
            .effect(&sequence(&[
                add_counters(target(), CounterKind::PlusOne, 2),
                add_counters(target(), CounterKind::Flying, 1),
                modify(
                    target(),
                    &[Modification::AddSubtype(Subtype::Angel)],
                    Duration::Indefinite,
                ),
            ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GUIDE: &str = Card::GuideOfSouls;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Three creatures provide energy for an attacking Angel")
            .interaction(&[Card::MotherOfRunes, Card::SavannahLions, Card::SuntailHawk])
            .battlefield(P0, &[GUIDE, Card::Plains, Card::Plains, Card::Plains])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(
                P0,
                &[Card::MotherOfRunes, Card::SavannahLions, Card::SuntailHawk],
            )
            .actions(&[
                ME.casts(Card::MotherOfRunes),
                Resolve,
                Resolve,
                ME.casts(Card::SavannahLions),
                Resolve,
                Resolve,
                ME.casts(Card::SuntailHawk),
                Resolve,
                Resolve,
                ME.life(23),
                ME.player_counters(CounterKind::Energy, 3),
                THEM.player_counters(CounterKind::Energy, 0),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GUIDE),
                ME.attacks_with(Card::SavannahLions),
                ME.done_attacking(),
                Resolve,
                ME.yes(),
                ME.player_counters(CounterKind::Energy, 0),
                ME.targets(Card::SavannahLions),
                Resolve,
                ME.counters(Card::SavannahLions, CounterKind::PlusOne, 2),
                ME.has_subtype(Card::SavannahLions, Subtype::Angel, true),
                ME.has_subtype(Card::SavannahLions, Subtype::Cat, true),
                ME.passes(),
                THEM.deciding(DecisionKind::Blocker, 2),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(3, TurnStep::EndOfCombat),
                THEM.life(16),
            ]),
        Scenario::new("Two energy cannot be paid on attack")
            .interaction(&[Card::MotherOfRunes, Card::SavannahLions])
            .battlefield(P0, &[GUIDE, Card::Plains, Card::Plains])
            .hand(P0, &[Card::MotherOfRunes, Card::SavannahLions])
            .actions(&[
                ME.casts(Card::MotherOfRunes),
                Resolve,
                Resolve,
                ME.casts(Card::SavannahLions),
                Resolve,
                Resolve,
                ME.player_counters(CounterKind::Energy, 2),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GUIDE),
                ME.done_attacking(),
                Resolve,
                ME.player_counters(CounterKind::Energy, 2),
                ME.counters(GUIDE, CounterKind::PlusOne, 0),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        Scenario::new(
            "Guide of Souls with Doubling Season doubles the +1/+1 counters but not energy",
        )
        .interaction(&[
            Card::DoublingSeason,
            Card::MotherOfRunes,
            Card::SavannahLions,
            Card::SuntailHawk,
        ])
        .battlefield(
            P0,
            &[
                GUIDE,
                Card::DoublingSeason,
                Card::Plains,
                Card::Plains,
                Card::Plains,
            ],
        )
        .hand(
            P0,
            &[Card::MotherOfRunes, Card::SavannahLions, Card::SuntailHawk],
        )
        .actions(&[
            ME.casts(Card::MotherOfRunes),
            Resolve,
            Resolve,
            ME.casts(Card::SavannahLions),
            Resolve,
            Resolve,
            ME.casts(Card::SuntailHawk),
            Resolve,
            Resolve,
            ME.player_counters(CounterKind::Energy, 3),
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Card::SavannahLions),
            ME.done_attacking(),
            Resolve,
            ME.yes(),
            ME.player_counters(CounterKind::Energy, 0),
            Resolve,
            ME.counters(Card::SavannahLions, CounterKind::PlusOne, 4),
            ME.counters(Card::SavannahLions, CounterKind::Flying, 2),
        ]),
        Scenario::new(
            "Guide of Souls with Hardened Scales puts three +1/+1 counters on the attacker",
        )
        .interaction(&[
            Card::HardenedScales,
            Card::MotherOfRunes,
            Card::SavannahLions,
            Card::SuntailHawk,
        ])
        .battlefield(
            P0,
            &[
                GUIDE,
                Card::HardenedScales,
                Card::Plains,
                Card::Plains,
                Card::Plains,
            ],
        )
        .hand(
            P0,
            &[Card::MotherOfRunes, Card::SavannahLions, Card::SuntailHawk],
        )
        .actions(&[
            ME.casts(Card::MotherOfRunes),
            Resolve,
            Resolve,
            ME.casts(Card::SavannahLions),
            Resolve,
            Resolve,
            ME.casts(Card::SuntailHawk),
            Resolve,
            Resolve,
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Card::SavannahLions),
            ME.done_attacking(),
            Resolve,
            ME.yes(),
            Resolve,
            ME.counters(Card::SavannahLions, CounterKind::PlusOne, 3),
            ME.counters(Card::SavannahLions, CounterKind::Flying, 1),
        ]),
    ];
}
