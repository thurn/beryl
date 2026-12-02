use crate::prelude::{
    Ability, Amount, Effect, Objects, Players, draw, each_opponent, gain_life, you,
};
use crate::render::render_ability;
use crate::trigger::Trigger;

/// The trigger of Faerie Mastermind's "Whenever an opponent draws their second card each turn,
/// you draw a card.", and of Tamiyo, Inquisitive Student's third card.
#[test]
fn an_nth_draw_trigger_renders_as_its_oracle_sentence() {
    static OPPONENTS: Trigger = Trigger::draws_nth(Players::EachOpponent, 2);
    static YOURS: Trigger = Trigger::draws_nth(Players::You, 3);
    static DRAW: Effect = draw(you(), 1);
    static GAIN: Effect = gain_life(you(), 1);
    assert_eq!(
        render_ability(&Ability::triggered(&OPPONENTS).effect(&GAIN)),
        "Whenever an opponent draws their second card each turn, you gain 1 life."
    );
    assert_eq!(
        render_ability(&Ability::triggered(&YOURS).effect(&DRAW)),
        "Whenever you draw your third card each turn, draw a card."
    );
}

/// The cards in a hand drawn this turn, as Sylvan Library's "cards in your hand drawn this
/// turn" names them.
#[test]
fn cards_drawn_this_turn_render_with_their_hand() {
    static LOSE: Effect = Effect::LoseLife {
        player: each_opponent(),
        amount: Amount::Count(&Objects::DrawnThisTurn(&Players::You)),
    };
    let text = render_ability(&Ability::spell().effect(&LOSE));
    assert_eq!(
        text,
        "Each opponent loses 1 life for each card in your hand drawn this turn."
    );
}
