//! Sacrificing a number of permanents of a player's choice, and annihilator, against the
//! Oracle text of Barter in Blood, Eldrazi Ravager and Ulamog's Crusher.

use super::{one_face, render};
use crate::prelude::{
    Ability, CardDef, Face, Filter, Players, Types, defending_player, sacrifice_chosen,
};

/// Barter in Blood: "Each player sacrifices two creatures of their choice."
#[test]
fn a_number_of_permanents_of_a_players_choice_renders_with_their_choice() {
    static BARTER: CardDef = one_face(
        "Test Barter",
        &[Face::EMPTY
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&sacrifice_chosen(
                Players::EachPlayer,
                Filter::Types(Types::CREATURE),
                2,
            ))])],
    );
    assert_eq!(
        render(&BARTER),
        "Each player sacrifices two creatures of their choice."
    );
}

/// Ulamog's Crusher's and Eldrazi Ravager's annihilator, with Oracle's reminder text.
#[test]
fn annihilator_renders_as_its_keyword_with_reminder_text() {
    static CRUSHER: CardDef = one_face(
        "Test Crusher",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(8, 8)
            .abilities(&[Ability::annihilator(2)])],
    );
    static RAVAGER: CardDef = one_face(
        "Test Ravager",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(4, 4)
            .abilities(&[Ability::annihilator(1)])],
    );
    assert_eq!(
        render(&CRUSHER),
        "Annihilator 2 (Whenever this creature attacks, defending player sacrifices two \
         permanents of their choice.)"
    );
    assert_eq!(
        render(&RAVAGER),
        "Annihilator 1 (Whenever this creature attacks, defending player sacrifices a \
         permanent of their choice.)"
    );
    assert_eq!(CRUSHER.front().abilities[0].annihilator_count(), Some(2));
}

/// The same trigger written out, as a card would say it with a filter: "Whenever this
/// creature attacks, defending player sacrifices a creature of their choice."
#[test]
fn defending_player_renders_by_name() {
    use crate::prelude::Trigger;
    static RAIDER: CardDef = one_face(
        "Test Raider",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .abilities(&[
                Ability::triggered(&Trigger::ATTACKS).effect(&sacrifice_chosen(
                    defending_player(),
                    Filter::Types(Types::CREATURE),
                    1,
                )),
            ])],
    );
    assert_eq!(
        render(&RAIDER),
        "Whenever this creature attacks, defending player sacrifices a creature of their choice."
    );
}

#[test]
fn keep_by_type_renders_separate_categories_and_a_union_category() {
    use crate::effect::build::keep_by_type_sacrifice_rest;
    use crate::render::render_ability;

    const NONLAND: Filter = Filter::Not(&Filter::Types(Types::LAND));
    const CATEGORIES: &[Types] = &[
        Types::ARTIFACT,
        Types::CREATURE,
        Types::ENCHANTMENT,
        Types::PLANESWALKER,
    ];
    const UNION: Types = Types::CREATURE.union(Types::PLANESWALKER);
    const SEPARATE: Ability = Ability::spell().effect(&keep_by_type_sacrifice_rest(
        Players::EachOpponent,
        NONLAND,
        CATEGORIES,
    ));
    const CHOICE: Ability = Ability::spell().effect(&keep_by_type_sacrifice_rest(
        Players::EachPlayer,
        Filter::Types(UNION),
        &[UNION],
    ));
    assert_eq!(
        render_ability(&SEPARATE),
        "Each opponent chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest."
    );
    assert_eq!(
        render_ability(&CHOICE),
        "Each player chooses a creature or planeswalker they control, then sacrifices the rest."
    );
}
