use crate::prelude::{Ability, Amount, add_mana_in_any_combination, draw, sequence, you};
use crate::render::render_ability;

#[test]
fn added_mana_in_any_combination_precedes_the_draw_in_oracle_text() {
    static EFFECT: crate::Effect = sequence(&[
        add_mana_in_any_combination(you(), Amount::Fixed(2)),
        draw(you(), 1),
    ]);
    assert_eq!(
        render_ability(&Ability::spell().effect(&EFFECT)),
        "Add two mana in any combination of colors. Draw a card."
    );
}
