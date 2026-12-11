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

    /// "Until end of turn": the lifelink granted in P0's turn is gone in P1's turn, so P0's
    /// creature blocking there gains no life.
    pub const SCENARIOS: &[Scenario] = &[Scenario::new("Heliod's lifelink ends at end of turn")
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
        ])];
}
