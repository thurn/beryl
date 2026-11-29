//! Independent reference for the mana types a permanent could produce.
//!
//! Implements: none. Checks the mana rules against the engine.

use crate::card::{AbilityKind, Amount, Words};
use crate::filter::Evaluate;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

/// Independent least-fixed-point computation of the mana types permanents matching `filter`
/// could produce (see CR 106.7), sharing no code with `mana::changes::could_produce`.
pub(super) fn reference_could_produce<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    controller: Seat,
    filter: &beryl_card::Filter,
    words: &Words,
) -> u8 {
    let battlefield = s.battlefield();
    let mut kinds = vec![0u8; battlefield.len()];
    for (i, &slot) in battlefield.iter().enumerate() {
        let mut mask = s.intrinsic_mana(t, slot);
        for (ability, a) in s.abilities(t, slot) {
            if a.kind() != AbilityKind::Mana {
                continue;
            }
            for term in a.product() {
                let n = if let Amount::Fixed(n) = term.amount {
                    n
                } else {
                    crate::interpret::amount_through(
                        s,
                        t,
                        slot,
                        term.amount,
                        Some(s.ability_words(slot, ability)),
                    )
                    .unwrap_or(1)
                };
                if n > 0
                    && let beryl_card::Kinds::Fixed(bits) = term.kinds
                {
                    mask |= bits;
                }
            }
        }
        kinds[i] = mask;
    }
    for _ in 0..6 {
        let mut changed = false;
        for (i, &slot) in battlefield.iter().enumerate() {
            let mut extra = 0u8;
            let c = s.controller(slot);
            for (ability, a) in s.abilities(t, slot) {
                if a.kind() != AbilityKind::Mana {
                    continue;
                }
                for term in a.product() {
                    let beryl_card::Kinds::CouldProduce(sub) = term.kinds else {
                        continue;
                    };
                    let w = s.ability_words(slot, ability);
                    let n = if let Amount::Fixed(n) = term.amount {
                        n
                    } else {
                        crate::interpret::amount_through(s, t, slot, term.amount, Some(w))
                            .unwrap_or(1)
                    };
                    if n == 0 {
                        continue;
                    }
                    for (j, &other) in battlefield.iter().enumerate() {
                        if sub.matches(s, t, other, c, &w) {
                            extra |= kinds[j];
                        }
                    }
                }
            }
            if kinds[i] | extra != kinds[i] {
                kinds[i] |= extra;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    battlefield
        .iter()
        .enumerate()
        .filter(|(_, slot)| filter.matches(s, t, **slot, controller, words))
        .fold(0u8, |acc, (i, _)| acc | kinds[i])
}
