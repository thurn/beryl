//! The designations a player can have, against the Oracle text of cards that give or read them.

use crate::prelude::{
    Ability, Condition, Filter, PlayerDesignation, Players, Trigger, Types, become_monarch, draw,
    gain_life, if_then, take_initiative, venture_into_undercity, you,
};
use crate::render::render_ability;

/// Queen Marchesa's and Palace Jailer's first ability, on no face, so "this permanent".
#[test]
fn becoming_the_monarch_renders_as_oracle_text() {
    static ABILITY: Ability = Ability::triggered(&Trigger::ENTERS).effect(&become_monarch(you()));
    assert_eq!(
        render_ability(&ABILITY),
        "When this permanent enters, you become the monarch."
    );
}

/// Seasoned Dungeoneer's first ability, on no face, so "this permanent".
#[test]
fn taking_the_initiative_renders_as_oracle_text() {
    static ABILITY: Ability = Ability::triggered(&Trigger::ENTERS).effect(&take_initiative(you()));
    assert_eq!(
        render_ability(&ABILITY),
        "When this permanent enters, you take the initiative."
    );
}

/// The initiative's last ability (CR 727.2), which no card prints.
#[test]
fn a_player_taking_the_initiative_triggers_as_its_rules_say() {
    static ABILITY: Ability = Ability::triggered(&Trigger::takes(
        PlayerDesignation::Initiative,
        Players::EachPlayer,
    ))
    .effect(&venture_into_undercity(Players::ThatPlayer));
    assert_eq!(
        render_ability(&ABILITY),
        "Whenever a player takes the initiative, that player ventures into Undercity."
    );
}

/// "Whenever you become the monarch" and "whenever an opponent becomes the monarch".
#[test]
fn becoming_the_monarch_as_a_trigger_says_who() {
    static THEIRS: Ability = Ability::triggered(&Trigger::takes(
        PlayerDesignation::Monarch,
        Players::EachOpponent,
    ))
    .effect(&draw(you(), 1));
    static YOURS: Ability =
        Ability::triggered(&Trigger::takes(PlayerDesignation::Monarch, Players::You))
            .effect(&gain_life(you(), 1));
    assert_eq!(
        render_ability(&YOURS),
        "Whenever you become the monarch, you gain 1 life."
    );
    assert_eq!(
        render_ability(&THEIRS),
        "Whenever an opponent becomes the monarch, draw a card."
    );
}

/// Professional Face-Breaker's trigger, with a draw for its Treasure.
#[test]
fn a_batch_of_combat_damage_renders_as_one_or_more_creatures() {
    static ABILITY: Ability = Ability::triggered(&Trigger::combat_damage_batch(
        Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)]),
        Players::EachPlayer,
    ))
    .effect(&draw(you(), 1));
    assert_eq!(
        render_ability(&ABILITY),
        "Whenever one or more creatures you control deal combat damage to a player, draw a card."
    );
}

/// An intervening condition on the monarch.
#[test]
fn holding_a_designation_renders_as_a_condition() {
    static ABILITY: Ability = Ability::spell().effect(&if_then(
        Condition::Holds(Players::You, PlayerDesignation::Monarch),
        &draw(you(), 1),
    ));
    assert_eq!(
        render_ability(&ABILITY),
        "If you're the monarch, draw a card."
    );
}

#[test]
fn entering_and_becoming_monstrous_share_one_trigger_paragraph() {
    use crate::prelude::{CardDef, Effect, Face, TargetKind, TargetSpec, card, destroy, target};

    static DESTROY: Effect = destroy(target());
    static PERMANENT: TargetSpec = TargetSpec::one(TargetKind::Permanent, Filter::Any);
    static CREATURE: CardDef = card(
        "Test Creature",
        &[Face::EMPTY.types(Types::CREATURE).abilities(&[
            Ability::triggered(&Trigger::ENTERS)
                .target(&PERMANENT)
                .effect(&DESTROY),
            Ability::triggered(&Trigger::BECOMES_MONSTROUS)
                .target(&PERMANENT)
                .effect(&DESTROY)
                .in_paragraph_before(),
        ])],
    );
    assert_eq!(
        crate::render::render(&CREATURE),
        "When this creature enters or becomes monstrous, destroy target permanent."
    );
}

#[test]
fn ascend_payoff_renders_its_life_condition_and_each_token() {
    use crate::Objects;
    use crate::effect::build::{create_copy, for_each_object, permanents};

    static ABILITY: Ability = Ability::spell().effect(&if_then(
        Condition::GainedLifeThisTurn(you()),
        &if_then(
            Condition::Holds(you(), PlayerDesignation::CitysBlessing),
            &for_each_object(
                permanents(Filter::All(&[
                    Filter::Token,
                    Filter::Whose(&Players::You),
                    Filter::EnteredThisTurn,
                ])),
                &create_copy(you(), Objects::Each),
            ),
        ),
    ));
    assert_eq!(
        render_ability(&ABILITY),
        "If you gained life this turn, if you have the city's blessing, for each token you control that entered this turn, create a token that's a copy of it."
    );
}
