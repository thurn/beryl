use crate::prelude::{
    Ability, Amount, Effect, add_mana_in_any_combination, add_mana_of_one_color, draw, sequence,
    you,
};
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

/// Ugin's Labyrinth's mana ability: two colorless mana with a card exiled with it, else one.
#[test]
fn a_product_that_doubles_under_a_condition_says_instead_after_the_mana() {
    use crate::prelude::{Comparison, Cost, ManaColor, Objects, Term};
    static TERMS: [Term; 1] = [Term::counted(
        ManaColor::Colorless,
        Amount::If {
            condition: &crate::Condition::Compare(
                Amount::Count(&Objects::ExiledWithThis),
                Comparison::AtLeast,
                Amount::Fixed(1),
            ),
            then: &Amount::Fixed(2),
            otherwise: &Amount::Fixed(1),
        },
    )];
    assert_eq!(
        render_ability(&Ability::mana_of(Cost::TAP, &TERMS)),
        "{T}: Add {C}. If a card is exiled with this permanent, add {C}{C} instead."
    );
}

/// Gemstone Caverns's mana ability: one mana of any color with a luck counter on it, else
/// one colorless mana.
#[test]
fn a_product_that_changes_kind_under_a_condition_says_instead_before_the_mana() {
    use crate::prelude::{Comparison, Cost, CounterKind, Kinds, Objects, Term};
    static LUCKY: crate::Condition = crate::Condition::Compare(
        Amount::Counters(Objects::This, CounterKind::Luck),
        Comparison::AtLeast,
        Amount::Fixed(1),
    );
    static TERMS: [Term; 2] = [
        Term {
            kinds: Kinds::Fixed(1 << 5),
            amount: Amount::If {
                condition: &LUCKY,
                then: &Amount::Fixed(0),
                otherwise: &Amount::Fixed(1),
            },
            uniform: false,
        },
        Term {
            kinds: Kinds::Fixed(0b1_1111),
            amount: Amount::If {
                condition: &LUCKY,
                then: &Amount::Fixed(1),
                otherwise: &Amount::Fixed(0),
            },
            uniform: true,
        },
    ];
    assert_eq!(
        render_ability(&Ability::mana_of(Cost::TAP, &TERMS)),
        "{T}: Add {C}. If this permanent has a luck counter on it, instead add one mana of \
         any color."
    );
}

/// Mox Opal's metalcraft ability.
#[test]
fn a_mana_ability_with_a_condition_says_when_it_may_be_activated() {
    use crate::prelude::{Comparison, Cost, Filter, ManaSet, Objects, Players, Types, Zone};
    static ABILITY: Ability =
        Ability::mana(Cost::TAP, ManaSet::any_color(1)).only_if(&crate::Condition::Compare(
            Amount::Count(&Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::All(&[
                    Filter::Types(Types::ARTIFACT),
                    Filter::Whose(&Players::You),
                ]),
            }),
            Comparison::AtLeast,
            Amount::Fixed(3),
        ));
    assert_eq!(
        render_ability(&ABILITY),
        "{T}: Add one mana of any color. Activate only if you control three or more artifacts."
    );
}

/// Gray Merchant of Asphodel's X, and a devotion to two colors.
#[test]
fn devotion_renders_as_the_players_devotion_to_its_colors() {
    use crate::prelude::{Colors, Players};
    static ONE: Effect = Effect::GainLife {
        player: you(),
        amount: Amount::Devotion {
            players: Players::You,
            colors: Colors::BLACK,
        },
    };
    static TWO: Effect = Effect::GainLife {
        player: you(),
        amount: Amount::Devotion {
            players: Players::You,
            colors: Colors(Colors::WHITE.0 | Colors::BLACK.0),
        },
    };
    assert_eq!(
        render_ability(&Ability::spell().effect(&ONE)),
        "You gain life equal to your devotion to black."
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&TWO)),
        "You gain life equal to your devotion to white and black."
    );
}

/// Ancient Tomb's and Adarkar Wastes' mana abilities, which deal damage after their mana
/// ([`Ability::mana_then`]). The Wastes' second ability adds either color, so it is not printed
/// on one line with its {C}.
#[test]
fn a_mana_ability_that_deals_damage_renders_as_its_oracle_text() {
    use super::{one_face, render};
    use crate::characteristics::Types;
    use crate::definition::{CardDef, Face};
    use crate::prelude::{Cost, ManaColor, ManaSet, add_mana, deal_damage_to};
    static TOMB: CardDef = one_face(
        "Ancient Tomb",
        &[Face::EMPTY
            .types(Types::LAND)
            .abilities(&[Ability::mana_then(
                Cost::TAP,
                &sequence(&[
                    add_mana(you(), ManaSet::of(ManaColor::Colorless, 2)),
                    deal_damage_to(you(), 2),
                ]),
            )])],
    );
    static WASTES: CardDef = one_face(
        "Adarkar Wastes",
        &[Face::EMPTY.types(Types::LAND).abilities(&[
            Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
            Ability::mana_then(
                Cost::TAP,
                &sequence(&[
                    add_mana(
                        you(),
                        ManaSet {
                            colors: 1 << ManaColor::White as u8 | 1 << ManaColor::Blue as u8,
                            amount: 1,
                        },
                    ),
                    deal_damage_to(you(), 1),
                ]),
            ),
        ])],
    );
    assert_eq!(
        render(&TOMB),
        "{T}: Add {C}{C}. This land deals 2 damage to you."
    );
    assert_eq!(
        render(&WASTES),
        "{T}: Add {C}.\n{T}: Add {W} or {U}. This land deals 1 damage to you."
    );
}

/// Simian Spirit Guide's mana ability, which works only in its owner's hand.
#[test]
fn a_mana_ability_of_a_card_in_a_hand_exiles_this_card_from_your_hand() {
    use crate::prelude::{Cost, CostAction, CostPart, ManaColor, ManaSet};
    let ability = Ability::mana(
        Cost::of_parts(&[CostPart::This(CostAction::Exile)]),
        ManaSet::one(ManaColor::Red),
    )
    .in_hand();
    assert_eq!(
        render_ability(&ability),
        "Exile this card from your hand: Add {R}."
    );
}

#[test]
fn one_color_mana_renders_fixed_and_variable_amounts() {
    static FIXED: Effect = add_mana_of_one_color(you(), Amount::Fixed(4));
    static X: Effect = add_mana_of_one_color(you(), Amount::X);
    assert_eq!(
        render_ability(&Ability::spell().effect(&FIXED)),
        "Add four mana of any one color."
    );
    assert_eq!(
        render_ability(&Ability::spell().effect(&X)),
        "Add X mana of any one color."
    );
}
