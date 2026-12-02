use crate::prelude::{Ability, Amount, Condition, Effect, Players, gain_life, if_then, you};
use crate::render::render_ability;

/// The second sentence of Kaito, Bane of Nightmares's "0: Surveil 2. Then draw a card for each
/// opponent who lost life this turn."
#[test]
fn a_draw_for_each_opponent_who_lost_life_renders_as_its_oracle_sentence() {
    static DRAW: Effect = Effect::Draw {
        player: you(),
        count: Amount::PlayersWho(
            Players::EachOpponent,
            &Condition::LostLifeThisTurn(Players::You),
        ),
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&DRAW)),
        "Draw a card for each opponent who lost life this turn."
    );
}

/// Bloodchief Ascension's and spectacle's question, asked of a player: "if you lost life this
/// turn".
#[test]
fn a_condition_on_lost_life_renders_as_its_oracle_clause() {
    static GAIN: Effect = if_then(Condition::LostLifeThisTurn(you()), &gain_life(you(), 2));
    assert_eq!(
        render_ability(&Ability::spell().effect(&GAIN)),
        "If you lost life this turn, you gain 2 life."
    );
}

/// Converge's count in an effect's amount: "You gain life equal to the number of colors of mana
/// spent to cast this spell", worded as Radiant Flames and Painful Truths word it.
#[test]
fn the_colors_of_mana_spent_render_as_converge_words_them() {
    static GAIN: Effect = Effect::GainLife {
        player: you(),
        amount: Amount::ColorsSpent,
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&GAIN)),
        "You gain life equal to the number of colors of mana spent to cast this spell."
    );
}
