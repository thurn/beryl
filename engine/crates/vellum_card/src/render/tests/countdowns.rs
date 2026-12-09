//! Fading, vanishing (with and without a number), sunburst and bloodthirst, each a keyword line
//! with Oracle's reminder text, and the condition bloodthirst reads on its own.

use super::{one_face, render};
use crate::prelude::{
    Ability, CardDef, Condition, Effect, Face, Players, Types, gain_life, when_enters, you,
};

/// Parallax Wave's first line: the fading replacement, with its upkeep trigger said by it.
#[test]
fn fading_renders_its_keyword_line_once_for_both_abilities() {
    static WAVE: CardDef = one_face(
        "Test Wave",
        &[Face::EMPTY
            .types(Types::ENCHANTMENT)
            .abilities(&[Ability::fading(5), Ability::fading_upkeep()])],
    );
    assert_eq!(
        render(&WAVE),
        "Fading 5 (This enchantment enters with five fade counters on it. At the beginning of \
         your upkeep, remove a fade counter from it. If you can't, sacrifice it.)"
    );
}

/// Keldon Marauders's first line: vanishing's three abilities as one keyword line.
#[test]
fn vanishing_renders_its_keyword_line_once_for_three_abilities() {
    static MARAUDER: CardDef = one_face(
        "Test Marauder",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            Ability::vanishing(2),
            Ability::vanishing_upkeep(),
            Ability::vanishing_sacrifice(),
        ])],
    );
    assert_eq!(
        render(&MARAUDER),
        "Vanishing 2 (This creature enters with two time counters on it. At the beginning of \
         your upkeep, remove a time counter from it. When the last is removed, sacrifice it.)"
    );
}

/// Tidewalker's vanishing without a number, after the ability that gives it its counters.
#[test]
fn vanishing_without_a_number_renders_from_its_upkeep_trigger() {
    static TIDE: CardDef = one_face(
        "Test Tide",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .abilities(&[Ability::vanishing_upkeep(), Ability::vanishing_sacrifice()])],
    );
    assert_eq!(
        render(&TIDE),
        "Vanishing (At the beginning of your upkeep, remove a time counter from this creature. \
         When the last is removed, sacrifice it.)"
    );
}

/// Pentad Prism's and Etched Oracle's sunburst: charge counters on an artifact and +1/+1
/// counters on a creature.
#[test]
fn sunburst_names_the_counters_its_face_gets() {
    static PRISM: CardDef = one_face(
        "Test Prism",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::sunburst()])],
    );
    static ORACLE: CardDef = one_face(
        "Test Oracle",
        &[Face::EMPTY
            .types(Types::ARTIFACT.union(Types::CREATURE))
            .abilities(&[Ability::sunburst()])],
    );
    assert_eq!(
        render(&PRISM),
        "Sunburst (This artifact enters with a charge counter on it for each color of mana spent \
         to cast it.)"
    );
    assert_eq!(
        render(&ORACLE),
        "Sunburst (This creature enters with a +1/+1 counter on it for each color of mana spent \
         to cast it.)"
    );
}

/// Stormblood Berserker's and Bloodrage Vampire's bloodthirst: two counters, and one.
#[test]
fn bloodthirst_counts_its_counters_in_words() {
    static BERSERKER: CardDef = one_face(
        "Test Berserker",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .abilities(&[Ability::bloodthirst(2)])],
    );
    static VAMPIRE: CardDef = one_face(
        "Test Vampire",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .abilities(&[Ability::bloodthirst(1)])],
    );
    assert_eq!(
        render(&BERSERKER),
        "Bloodthirst 2 (If an opponent was dealt damage this turn, this creature enters with two \
         +1/+1 counters on it.)"
    );
    assert_eq!(
        render(&VAMPIRE),
        "Bloodthirst 1 (If an opponent was dealt damage this turn, this creature enters with a \
         +1/+1 counter on it.)"
    );
}

/// Bloodthirst's condition said alone, as an intervening "if".
#[test]
fn the_dealt_damage_condition_renders_alone() {
    static GAIN: Effect = gain_life(you(), 1);
    static SCOUT: CardDef = one_face(
        "Test Scout",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            when_enters(&GAIN).only_if(&Condition::DealtDamageThisTurn(Players::EachOpponent))
        ])],
    );
    assert_eq!(
        render(&SCOUT),
        "When this creature enters, if an opponent was dealt damage this turn, you gain 1 life."
    );
}
