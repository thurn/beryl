//! Convoke's cost is read from spells in hand, before they are cast. Its controls
//! replace those spells as well as the family's permanents and stack spells.

use super::{Choice, Decision, GameTable, InTable, Keywords, Layout, Observation, State};
use vellum_engine::card::{Colors, Types};
use vellum_engine::layout::Queue;
use vellum_engine::state::StackEntry;

pub(super) fn objects<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    family: &InTable,
) -> Vec<(L::Slot, L::Card)> {
    let mut found = Vec::new();
    for owner in s.players().in_seat_order() {
        for &slot in s.hand_by_definition(owner).as_slice() {
            let Some(card) = Observation::new(s, owner).card(slot) else {
                continue;
            };
            let keywords = t.def(card).front().keywords;
            if (keywords.intersects(Keywords::CONVOKE) || keywords.intersects(Keywords::IMPROVISE))
                && let Some(stand_in) = family.stand_in_of(card)
            {
                found.push((slot, stand_in));
            }
        }
    }
    found
}

/// Cut positions with a spell in its owner's hand and at least three creatures
/// of two colors that player controls. The seeded games provide the board.
pub(super) fn eligible(s: &State, t: &GameTable, family: &InTable) -> bool {
    objects(s, t, family).iter().any(|&(slot, _)| {
        let Some(owner) = s.object(slot).owner() else {
            return false;
        };
        let creatures: Vec<_> = s
            .permanents_with_derived()
            .filter_map(|(slot, _)| {
                (s.controller(slot) == owner && s.types(t, slot).intersects(Types::CREATURE))
                    .then_some(slot)
            })
            .collect();
        creatures.len() >= 3
            && Colors::EACH
                .iter()
                .filter(|&&color| {
                    creatures
                        .iter()
                        .any(|&slot| s.colors(t, slot).intersects(color))
                })
                .count()
                >= 2
    })
}

/// A decision offered while casting a convoke spell was built with convoke. Its
/// stand-in may not be payable, so applying that decision to the control is invalid.
pub(super) fn casting<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    family: &InTable,
    d: &Decision<L>,
    c: Choice,
) -> bool {
    if let Some(vellum_engine::Opt::Cast { slot, .. }) = d.candidates.option(c)
        && objects(s, t, family).iter().any(|&(hand, _)| hand == slot)
    {
        return true;
    }
    if !matches!(s.pending(), vellum_engine::state::Pending::Casting(_)) {
        return false;
    }
    s.stack().iter().filter_map(StackEntry::spell).any(|spell| {
        let Some(owner) = s.object(spell.slot).owner() else {
            return false;
        };
        let Some(card) = Observation::new(s, owner).card(spell.slot) else {
            return false;
        };
        let keywords = t.def(card).front().keywords;
        family.stand_in_of(card).is_some()
            && (keywords.intersects(Keywords::CONVOKE) || keywords.intersects(Keywords::IMPROVISE))
    })
}
