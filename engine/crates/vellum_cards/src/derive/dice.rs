//! Generated scenarios of a card that rolls a die ([`Effect::RollDie`]): each starting
//! position is played once for each end of each row of the results table, with the roll fixed
//! there ([`Scenario::rolls`]), so that each row runs and a row that started or ended one
//! result away would show.

use std::cell::RefCell;

use vellum_card::{Behavior, CardDef, Effect};
use vellum_scenario::Scenario;

/// The most die rolls one scenario fixes: more than any generated scenario makes.
const ROLLS: usize = 8;

/// `positions`, each once for each result to fix the card's die rolls at, or once with no
/// result fixed when the card rolls no die.
pub(super) fn with_rolls<P: Copy, W: Copy>(
    def: &CardDef,
    positions: Vec<(P, W)>,
) -> Vec<(P, W, Option<u8>)> {
    let results = results(def);
    positions
        .into_iter()
        .flat_map(|(place, witness)| {
            let rolled: Vec<Option<u8>> = if results.is_empty() {
                vec![None]
            } else {
                results.iter().copied().map(Some).collect()
            };
            rolled.into_iter().map(move |r| (place, witness, r))
        })
        .collect()
}

/// `start` with its die rolls all coming up `result`, if one is given.
pub(super) fn rolling(start: &Scenario, result: Option<u8>) -> Scenario {
    match result {
        Some(result) => start.rolls(Vec::leak(vec![result; ROLLS])),
        None => *start,
    }
}

/// The ends of the rows of every results table on the card, in order, each once; a row
/// with no upper end ends at the die's last face.
fn results(def: &CardDef) -> Vec<u8> {
    let results = RefCell::new(Vec::new());
    for ability in def.faces.iter().flat_map(|face| face.abilities) {
        let Behavior::Data(effect) = ability.body() else {
            continue;
        };
        effect.any(&|instruction| {
            if let Effect::RollDie(vellum_card::Roll {
                sides,
                results: rows,
                ..
            }) = *instruction
            {
                let mut results = results.borrow_mut();
                for end in rows.iter().flat_map(|row| [row.low, row.high.min(sides)]) {
                    if !results.contains(&end) {
                        results.push(end);
                    }
                }
            }
            false
        });
    }
    results.into_inner()
}
