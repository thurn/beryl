//! Facts read from small test definitions.

use super::card_facts;
use vellum_card::card::Types;
use vellum_card::{Ability, CardDef, Face};

#[test]
fn any_number_of_hand_cards_to_the_bottom_is_exported_as_a_resolution_choice() {
    use vellum_card::effect::build::{put_any_on_bottom, you};

    static CARD: CardDef = vellum_card::card(
        "Test Bottom",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&put_any_on_bottom(you()))])],
    );
    let facts = card_facts(&CARD);
    let json = serde_json::to_value(facts).unwrap();
    let ability = &json["faces"][0]["abilities"][0];
    assert!(ability.get("targets").is_none());
    assert_eq!(
        ability["instructions"],
        serde_json::json!([{"kind": "PutAnyOnBottom", "player": "You"}])
    );
}

#[test]
fn transformed_returns_keep_their_exported_instruction_names() {
    use vellum_card::effect::build::{
        return_transformed, return_transformed_under, sequence, those, you,
    };

    static CARD: CardDef = vellum_card::card(
        "Test Returns",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&sequence(&[
                return_transformed(those()),
                return_transformed_under(those(), you()),
            ]))])],
    );
    let facts = serde_json::to_value(card_facts(&CARD)).unwrap();
    assert_eq!(
        facts["faces"][0]["abilities"][0]["instructions"],
        serde_json::json!([
            {"kind": "ReturnTransformed", "objects": "Those"},
            {"kind": "ReturnTransformedUnder", "objects": "Those", "others": "You"},
        ])
    );
}

#[test]
fn triggers_in_one_oracle_paragraph_keep_their_ability_indices() {
    use vellum_card::effect::build::{draw, you};
    use vellum_card::phrases::{when_enters, whenever_attacks};

    static CARD: CardDef = vellum_card::card(
        "Test Trigger",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::CREATURE)
            .abilities(&[
                when_enters(&draw(you(), 1)),
                whenever_attacks(&draw(you(), 1)).in_paragraph_before(),
            ])],
    );
    let json = serde_json::to_value(card_facts(&CARD)).unwrap();
    let abilities = &json["faces"][0]["abilities"];
    assert_eq!(abilities[0]["index"], "Own 0");
    assert!(abilities[0].get("shares_paragraph").is_none());
    assert_eq!(abilities[1]["index"], "Own 1");
    assert_eq!(abilities[1]["shares_paragraph"], true);
}
