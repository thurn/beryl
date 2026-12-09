//! Ward's keyword line for each form of its cost, and ward granted by another permanent,
//! against their Oracle text.

use super::{one_face, render};
use crate::mana;
use crate::prelude::{
    Ability, CardDef, Cost, CostPart, Face, Filter, LayerSpec, Modification, Objects, Types,
};

fn ward(cost: Cost) -> String {
    let abilities: &'static [Ability] = Box::leak(Box::new([Ability::ward(cost)]));
    let face = Face::EMPTY.types(Types::CREATURE).abilities(abilities);
    let card: &'static CardDef =
        Box::leak(Box::new(one_face("Test Ward", Box::leak(Box::new([face])))));
    render(card)
}

#[test]
fn ward_renders_a_mana_cost_after_a_space_and_any_other_after_a_dash() {
    assert_eq!(ward(Cost::mana(mana("{4}"))), "Ward {4}");
    assert_eq!(
        ward(Cost::part(&CostPart::Life(2))),
        "Ward\u{2014}Pay 2 life."
    );
    assert_eq!(
        ward(Cost::part(&const { CostPart::discard(Filter::Any) })),
        "Ward\u{2014}Discard a card."
    );
    assert_eq!(
        ward(Cost::of(mana("{2}"), &[CostPart::Life(2)])),
        "Ward\u{2014}{2}, Pay 2 life."
    );
    assert_eq!(
        ward(Cost::part(&const { CostPart::sacrifice_n(Filter::Any, 2) })),
        "Ward\u{2014}Sacrifice two permanents."
    );
}

#[test]
fn granted_ward_renders_inside_the_grant() {
    static BOOTS: CardDef = one_face(
        "Test Boots",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::static_ability(&LayerSpec {
                affected: Objects::AttachedTo,
                condition: None,
                modifications: &[Modification::grant(0)],
            })])
            .grants(&[Ability::ward(Cost::part(&CostPart::Life(2)))])],
    );
    assert!(
        render(&BOOTS).contains("has \"Ward\u{2014}Pay 2 life.\""),
        "{}",
        render(&BOOTS)
    );
}
