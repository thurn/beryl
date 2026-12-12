//! A die roll and its results table, and a flavor word, against Oracle text.

use super::{one_face, render};
use crate::prelude::{
    Ability, Amount, CardDef, Cost, Effect, Face, FlavorWord, LibraryOrder, Taken, Types, dig,
    draw, mana, row, row_up, sequence, you,
};

/// Arcane Investigator: the flavor word, the roll, and a row a line, with the em dash and bar
/// the card store prints.
#[test]
fn a_table_renders_a_row_to_a_line_after_its_flavor_word() {
    static INVESTIGATOR: CardDef = one_face(
        "Test Investigator",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .abilities(&[
                Ability::activated(Cost::mana(mana("{5}{U}"))).effect(&Effect::roll_d(
                    20,
                    &[
                        row(1, 9, &[draw(you(), 1)]),
                        row(10, 20, &[dig(you(), 3, Taken::Put(1), LibraryOrder::Any)]),
                    ],
                )),
            ])
            .flavor_words(&[FlavorWord::new(0, "Search the Room")])],
    );
    assert_eq!(
        render(&INVESTIGATOR),
        "Search the Room — {5}{U}: Roll a d20.\n1—9 | Draw a card.\n10—20 | Look at the top \
         three cards of your library. Put one of them into your hand and the rest on the bottom \
         of your library in any order."
    );
}

/// A row with one result and a row with no upper end, "N+".
#[test]
fn a_single_result_and_an_open_row_render_as_printed() {
    static ROLLER: CardDef = one_face(
        "Test Roller",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::activated(Cost::NONE).effect(&Effect::roll_d(
                6,
                &[
                    row(1, 1, &[draw(you(), 1)]),
                    row(2, 5, &[draw(you(), 2)]),
                    row_up(6, &[draw(you(), 3)]),
                ],
            ))])],
    );
    assert_eq!(
        render(&ROLLER),
        "{0}: Roll a d6.\n1 | Draw a card.\n2—5 | Draw two cards.\n6+ | Draw three cards."
    );
}

/// A roll with no results table renders as the one sentence "Roll a d20.", and the instruction
/// after it, which reads the result as its amount, follows as its own sentence.
#[test]
fn a_roll_without_a_table_is_one_sentence() {
    static AMOUNT: Effect = sequence(&[
        Effect::roll_d(20, &[]),
        Effect::GainLife {
            player: you(),
            amount: Amount::ThatMany,
        },
    ]);
    static ROLLER: CardDef = one_face(
        "Test Roller",
        &[Face::EMPTY
            .types(Types::ARTIFACT)
            .abilities(&[Ability::activated(Cost::NONE).effect(&AMOUNT)])],
    );
    assert!(
        render(&ROLLER).starts_with("{0}: Roll a d20. "),
        "{}",
        render(&ROLLER)
    );
}
