// Generated from the card store by `just card header`: notes go below the end marker.
//! Heliod, Sun-Crowned {2}{W}
//! Legendary Enchantment Creature — God, 5/5
//!
//! Indestructible
//! As long as your devotion to white is less than five, Heliod isn't a creature.
//! Whenever you gain life, put a +1/+1 counter on target creature or enchantment you control.
//! {1}{W}: Another target creature gains lifelink until end of turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::HeliodSunCrowned
    .keywords(Keywords::INDESTRUCTIBLE)
    .abilities(&[
        not_creature_below_devotion(Colors::WHITE, 5),
        Ability::triggered(&Trigger::YOU_GAIN_LIFE)
            .target(&TargetSpec::permanent(Filter::All(&[
                Filter::Types(Types::CREATURE.union(Types::ENCHANTMENT)),
                Filter::Whose(&Players::You),
            ])))
            .effect(&add_counters(target(), CounterKind::PlusOne, 1)),
        Ability::activated(Cost::mana(mana("{1}{W}")))
            .target(&TargetSpec::creature().other())
            .effect(&modify(
                target(),
                &[Modification::AddKeywords(Keywords::LIFELINK)],
                Duration::EndOfTurn,
            )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HELIOD: &str = Card::HeliodSunCrowned;
    const LION: &str = Card::SavannahLions;
    const LIFELINKER: &str = Card::ChildOfNight;
    const BEARS: &str = Card::GrizzlyBears;

    pub const SCENARIOS: &[Scenario] = &[
        // The ability ends with the turn: the lifelink granted in P0's turn is gone in P1's
        // turn, so P0's creature blocking there gains no life.
        Scenario::new("Heliod's lifelink ends at end of turn")
            .battlefield(P0, &[HELIOD, Prop::Vanilla, Card::Plains, Card::Plains])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, &[Card::Plains; 3])
            .library(P1, &[Card::Plains; 3])
            .actions(&[
                ME.activates(HELIOD, 2),
                ME.targets(Prop::Vanilla),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                ME.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(2, TurnStep::EndOfCombat),
                ME.life(20),
            ]),
        Scenario::new("Heliod with devotion 4 is not a creature and loses the God type")
            .battlefield(P0, &[HELIOD, LION, LION, LION])
            .actions(&[
                ME.creature(HELIOD, false),
                ME.has_subtype(HELIOD, Subtype::God, false),
            ]),
        Scenario::new("Heliod with devotion 5 is a 5/5 creature")
            .battlefield(P0, &[HELIOD, LION, LION, LION, LION])
            .actions(&[ME.creature(HELIOD, true), ME.pt(HELIOD, 5, 5)]),
        Scenario::new("a hybrid mana symbol counts toward Heliod's devotion once")
            .interaction(&[Card::LurrusOfTheDreamDen])
            .battlefield(P0, &[HELIOD, Card::LurrusOfTheDreamDen, LION, LION])
            .actions(&[ME.creature(HELIOD, true)]),
        Scenario::new("Heliod keeps its counters while it is not a creature")
            .permanents(
                P0,
                &[Permanent::new(HELIOD).counters(CounterKind::PlusOne, 2)],
            )
            .actions(&[
                ME.creature(HELIOD, false),
                ME.counters(HELIOD, CounterKind::PlusOne, 2),
            ]),
        Scenario::new("one lifelinker blocked by two creatures gives Heliod one trigger")
            .battlefield(P0, &[HELIOD, LIFELINKER])
            .battlefield(P1, &[BEARS, BEARS])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(LIFELINKER),
                THEM.chooses(DecisionKind::Blocker, BEARS),
                THEM.chooses(DecisionKind::Blocker, BEARS),
                ME.chooses(DecisionKind::DamageDivision, BEARS),
                advance_to(1, TurnStep::PostcombatMain),
                ME.counters(HELIOD, CounterKind::PlusOne, 1),
            ]),
        Scenario::new("two lifelinkers dealing damage give Heliod two triggers")
            .battlefield(P0, &[HELIOD, LIFELINKER, LIFELINKER])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(LIFELINKER),
                ME.attacks_with(LIFELINKER),
                ME.targets(HELIOD),
                ME.targets(HELIOD),
                advance_to(1, TurnStep::PostcombatMain),
                ME.counters(HELIOD, CounterKind::PlusOne, 2),
            ]),
        Scenario::new("a white permanent dying in combat takes Heliod out of the attack")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[HELIOD, LION, LION, LION, LION])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.attacks_with(HELIOD),
                ME.done_attacking(),
                ME.attacking(HELIOD, 1),
                THEM.casts(Card::LightningBolt),
                THEM.targets(LION),
                ME.creature(HELIOD, false),
                ME.attacking(HELIOD, 0),
            ]),
    ];
}
