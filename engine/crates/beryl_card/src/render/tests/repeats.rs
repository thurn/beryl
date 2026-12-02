//! A process repeated after its first pass ([`Effect::Repeat`]): at its player's choice, or
//! while a condition holds.

use crate::Types;
use crate::ability::Ability;
use crate::effect::build::{
    draw, lose_life, may_repeat, repeat_while, reveal, those, top_of_library, you,
};
use crate::effect::{Condition, Effect, Players};
use crate::filter::Filter;

use super::super::render_ability;

/// A process its player may repeat, as Ad Nauseam's: "You may repeat this process any number
/// of times" closes the body's sentences.
#[test]
fn a_process_its_player_may_repeat_renders_as_its_last_sentence() {
    static BODY: Effect = Effect::Sequence(&[draw(you(), 1), lose_life(you(), 1)]);
    static REPEAT: Effect = may_repeat(you(), &BODY);
    assert_eq!(
        render_ability(&Ability::spell().effect(&REPEAT)),
        "Draw a card. You lose 1 life. You may repeat this process any number of times."
    );
}

/// A process repeated while what it did satisfies a condition, as Countryside Crusher's
/// upkeep trigger repeats while it reveals lands.
#[test]
fn a_process_repeated_while_a_condition_holds_renders_its_condition() {
    static IS_LAND: Condition = Condition::Is(those(), Filter::Types(Types::LAND));
    static BODY: Effect = reveal(top_of_library(&Players::You, 1));
    static CRUSHER: Effect = repeat_while(you(), &BODY, &IS_LAND);
    assert_eq!(
        render_ability(&Ability::spell().effect(&CRUSHER)),
        "Reveal the top card of your library. If it's a land card, repeat this process."
    );
}
