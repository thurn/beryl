use super::{one_face, render};
use crate::{CardDef, CastingOption, Face, Keywords, Types, mana};

#[test]
fn devoid_renders_before_kicker_and_other_keywords() {
    static CARD: CardDef = one_face(
        "Test Creature",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .keywords(Keywords::DEVOID.union(Keywords::FLYING))
            .casting(&[CastingOption::Kicker {
                cost: mana("{1}{C}"),
                min_x: 0,
            }])],
    );
    let text = render(&CARD);
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines[0], "Devoid (This card has no color.)");
    assert!(lines[1].starts_with("Kicker {1}{C}"), "{text}");
    assert_eq!(lines[2..], ["Flying"]);
}
