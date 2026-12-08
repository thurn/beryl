//! Looks up the printed bodies of mana abilities a permanent can activate.
//!
//! Implements: none. Reads characteristics and checks activation conditions.

use crate::card::{Ability, FaceAbility, FaceIx, ManaColor, ObjectAbility};
use crate::layout::Layout;
use crate::state::{State, TriggeredAbility};
use crate::table::{GameTable, is_instant_mana, is_sacrificed, is_simple};

use super::super::{changes, sources::allowed};

/// The card, face, index and ability of `ability`, an ability of a card under the merged
/// permanent in `slot` ([`ObjectAbility::Merged`]), if it is a mana ability that makes
/// `color` now. Out of line: only a game with a card that merges has one.
#[cold]
#[inline(never)]
pub(super) fn merged_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    color: ManaColor,
) -> Option<(L::Card, FaceIx, TriggeredAbility, &'static Ability)> {
    let (card, face, i, a) = s.merged_ability(t, slot, ability)?;
    makes_now(s, t, slot, ability, a, color).then_some((card, face, TriggeredAbility::own(i), a))
}

/// The card, face, ability reference and ability of a granted mana ability that makes `color`.
#[cold]
#[inline(never)]
pub(super) fn granted_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    k: u8,
    a: &'static Ability,
    color: ManaColor,
) -> Option<(L::Card, FaceIx, TriggeredAbility, &'static Ability)> {
    makes_now(s, t, slot, ability, a, color).then(|| {
        let (_, row) = s.granted_row(slot, k)?;
        Some((
            row.card,
            FaceIx::FRONT,
            TriggeredAbility::of(FaceAbility::Grant(row.grant)),
            a,
        ))
    })?
}

/// The card, face, ability reference and ability of a mana ability lent to the permanent in
/// `slot` from another card ([`ObjectAbility::Lent`]) that makes `color`. Its activation names
/// the lending card's own ability, as a merged permanent's does.
#[cold]
#[inline(never)]
pub(super) fn lent_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    color: ManaColor,
) -> Option<(L::Card, FaceIx, TriggeredAbility, &'static Ability)> {
    let (card, face, i, a) = s.lent_ability(t, slot, ability)?;
    makes_now(s, t, slot, ability, a, color).then_some((card, face, TriggeredAbility::own(i), a))
}

/// Whether `a`, an unrestricted mana ability of the permanent in `slot`, makes `color` and its
/// controller may activate it now ([`allowed`]).
pub(super) fn makes_now<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
    color: ManaColor,
) -> bool {
    if !(is_simple(a) || is_sacrificed(a) || is_instant_mana(a)) {
        return false;
    }
    let made = a.produces();
    let words = || s.ability_words(slot, ability);
    let makes_color = made.includes(color)
        || (made == crate::card::ManaSet::NONE
            && crate::table::has_dynamic_kinds(a)
            && changes::dynamic_kinds(s, t, slot, a, &words()) & (1 << color.index()) != 0);
    makes_color
        && ((a.only_if_you_control().is_none() && a.condition().is_none())
            || allowed(s, t, slot, a, s.controller(slot), words))
}
