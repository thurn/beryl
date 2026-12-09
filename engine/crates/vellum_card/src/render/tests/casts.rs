use crate::prelude::{
    Ability, Amount, Comparison, Condition, CounterKind, Effect, Filter, Objects, Players, Trigger,
    counter, mana,
};
use crate::render::render_ability;

/// Chalice of the Void's second ability: a cast trigger whose spell's mana value is compared
/// with an amount read for the artifact ([`Filter::ManaValueIs`]).
#[test]
fn a_mana_value_equal_to_an_amount_renders_as_its_oracle_sentence() {
    static CHARGE: Amount = Amount::Counters(Objects::This, CounterKind::Charge);
    static CHALICE: Ability = Ability::triggered(&Trigger::casts(
        Players::EachPlayer,
        Filter::ManaValueIs(&CHARGE),
    ))
    .effect(&counter(Objects::TriggeredOn));
    assert_eq!(
        render_ability(&CHALICE),
        "Whenever a player casts a spell with mana value equal to the number of charge counters \
         on this permanent, counter that spell."
    );
}

#[test]
fn spent_mana_condition_and_zero_mana_spent_render_as_oracle_text() {
    static VIBRANCE_RED: Ability = Ability::triggered(&Trigger::ENTERS)
        .only_if(&Condition::SpentMana(mana("{R}{R}")))
        .effect(&Effect::GainLife {
            player: Players::You,
            amount: Amount::Fixed(2),
        });
    static LAVINIA_TRIGGER: Ability =
        Ability::triggered(&Trigger::casts(Players::EachOpponent, Filter::Any))
            .only_if(&Condition::Compare(
                Amount::ManaSpent(Objects::TriggeredOn),
                Comparison::Equal,
                Amount::Fixed(0),
            ))
            .effect(&counter(Objects::TriggeredOn));
    assert_eq!(
        render_ability(&VIBRANCE_RED),
        "When this permanent enters, if {R}{R} was spent to cast it, you gain 2 life."
    );
    assert_eq!(
        render_ability(&LAVINIA_TRIGGER),
        "Whenever an opponent casts a spell, if no mana was spent to cast it, counter that spell."
    );
}

#[test]
fn a_fixed_cast_limit_renders_the_first_prohibited_mana_value() {
    use crate::{Governed, RuleChange, Types, When};

    static LIMIT: Ability = Ability::rule_change(&RuleChange {
        players: Players::EachPlayer,
        what: Governed::CastSpells(Filter::All(&[
            Filter::Not(&Filter::Types(Types::CREATURE)),
            Filter::ManaValueGreaterThan(&Amount::Fixed(3)),
        ])),
        when: When::Never,
    });
    assert_eq!(
        render_ability(&LIMIT),
        "Noncreature spells with mana value 4 or greater can't be cast."
    );
}
