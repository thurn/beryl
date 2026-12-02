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

/// Eldrazi Temple's restricted mana, which pays for spells and for abilities of colorless
/// Eldrazi, and a colored spell.
#[test]
fn restricted_mana_for_spells_and_abilities_renders_as_its_oracle_text() {
    use crate::prelude::{Filter, ManaRestriction, ManaSet, Subtype};
    const COLORLESS_ELDRAZI: Filter =
        Filter::All(&[Filter::Subtype(Subtype::Eldrazi), Filter::Colorless]);
    static ELDRAZI: ManaRestriction = ManaRestriction {
        cast: COLORLESS_ELDRAZI,
        abilities: Some(&COLORLESS_ELDRAZI),
        of_chosen_type: false,
        rider: None,
    };
    static COLORED: ManaRestriction = ManaRestriction {
        cast: Filter::Colored,
        abilities: None,
        of_chosen_type: false,
        rider: None,
    };
    let two = ManaSet {
        colors: 1 << 5,
        amount: 2,
    };
    assert_eq!(
        render_ability(&Ability::tap_for_mana(two).spent_only(&ELDRAZI)),
        "{T}: Add {C}{C}. Spend this mana only to cast colorless Eldrazi spells or activate \
         abilities of colorless Eldrazi."
    );
    assert_eq!(
        render_ability(&Ability::tap_for_mana(two).spent_only(&COLORED)),
        "{T}: Add {C}{C}. Spend this mana only to cast a colored spell."
    );
}
