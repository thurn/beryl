//! A results table covers each result of its die once, its rows in order
//! ([`Malformed::DieTable`]).

use crate::ability::Ability;
use crate::check::Malformed;
use crate::cost::Cost;
use crate::definition::{CardDef, Face, Shape};
use crate::effect::build::{draw, you};
use crate::effect::{DieResult, Effect, row, row_up};

fn check(sides: u8, results: &[DieResult]) -> Result<(), Malformed> {
    let results: &'static [DieResult] = Box::leak(results.to_vec().into_boxed_slice());
    let effect: &'static Effect = Box::leak(Box::new(Effect::roll_d(sides, results)));
    let abilities: &'static [Ability] =
        Box::leak(Box::new([Ability::activated(Cost::NONE).effect(effect)]));
    let face: &'static Face = Box::leak(Box::new(Face::EMPTY.abilities(abilities)));
    CardDef {
        name: "Test",
        shape: Shape::Single,
        faces: std::slice::from_ref(face),
        tokens: &[],
    }
    .check()
}

const DRAW: &[Effect] = &[draw(you(), 1)];

#[test]
fn a_table_covers_each_result_once() {
    assert_eq!(check(20, &[row(1, 9, DRAW), row(10, 20, DRAW)]), Ok(()));
    assert_eq!(check(20, &[row(1, 9, DRAW), row_up(10, DRAW)]), Ok(()));
    assert_eq!(check(20, &[row(1, 20, DRAW)]), Ok(()));
    // A roll whose result a later instruction reads has no table.
    assert_eq!(check(20, &[]), Ok(()));
}

#[test]
fn a_table_with_a_gap_an_overlap_or_a_result_off_the_die_is_refused() {
    for (sides, results) in [
        (20, &[row(1, 9, DRAW), row(11, 20, DRAW)][..]),
        (20, &[row(1, 10, DRAW), row(10, 20, DRAW)]),
        (20, &[row(2, 20, DRAW)]),
        (20, &[row(1, 9, DRAW)]),
        (20, &[row(1, 21, DRAW)]),
        (20, &[row(10, 20, DRAW), row(1, 9, DRAW)]),
        (20, &[row_up(1, DRAW), row(10, 20, DRAW)]),
        (0, &[]),
    ] {
        assert_eq!(
            check(sides, results),
            Err(Malformed::DieTable),
            "{results:?}"
        );
    }
}
