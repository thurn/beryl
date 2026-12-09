//! Mana an effect offers to take as it resolves, as Azorius Aethermage and Eldrazi Obligator
//! say it.

use crate::effect::Effect;
use crate::effect::build::{draw, gain_life, if_then, if_you_do, may_pay, sequence, you};
use crate::mana::mana;
use crate::prelude::Ability;
use crate::render::render_ability;

/// Azorius Aethermage's "you may pay {1}. If you do, draw a card." and a payment of
/// {1}{C}, as Eldrazi Obligator's.
#[test]
fn an_optional_payment_of_mana_renders_with_its_cost_and_if_you_do() {
    static DRAW: Effect = sequence(&[
        may_pay(you(), mana("{1}")),
        if_then(if_you_do(), &draw(you(), 1)),
    ]);
    static GAIN: Effect = sequence(&[
        may_pay(you(), mana("{1}{C}")),
        if_then(if_you_do(), &gain_life(you(), 2)),
    ]);
    assert_eq!(
        render_ability(&Ability::spell().effect(&DRAW)),
        "You may pay {1}. If you do, draw a card."
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&GAIN)),
        "You may pay {1}{C}. If you do, you gain 2 life."
    );
}
