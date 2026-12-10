//! Whether a mana ability may be activated now: its "Activate only if" restrictions, and the
//! exhaust limit of a mana ability that can be activated only once.
//!
//! Implements: none. Reads for the mana solver the limits the casting module implements.

use crate::card::{Ability, Limit, ObjectAbility, Words};
use crate::filter::Evaluate as _;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

/// Whether `player` may activate a mana ability of the permanent in `slot` now (see
/// [CR 602.5](https://yawgatog.com/resources/magic-rules/#R6025)): "A player can't begin to
/// activate an ability that's prohibited from being activated." Its "Activate only if you
/// control" and its "Activate only if [condition]" ([`Ability::condition`]) are read through
/// the words `words` returns, the second out of line, since only a game with such a card reads
/// one. The words are read only for an ability with one of the two, since most mana abilities
/// have neither. Whether an exhaust mana ability was activated is [`used_up`]'s, asked only
/// where such an ability can be activated: as a planned source and as an option at priority.
#[inline]
pub(super) fn allowed<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    a: &Ability,
    player: Seat,
    words: impl FnOnce() -> Words,
) -> bool {
    let (only_if_you_control, condition) = (a.only_if_you_control(), a.condition());
    if only_if_you_control.is_none() && condition.is_none() {
        return true;
    }
    let words = words();
    only_if_you_control.is_none_or(|f| {
        s.battlefield()
            .iter()
            .any(|&other| s.controller(other) == player && f.matches(s, t, other, player, &words))
    }) && condition
        .is_none_or(|condition| crate::interpret::holds_for_source(s, t, slot, condition, words))
}

/// Whether `a`, the ability `ability` of the permanent in `slot`, can be activated only once and
/// has been (see [CR 702.177a]): "'Exhaust — [Cost]: [Effect]' means '[Cost]: [Effect].
/// Activate only once.'" Only an exhaust mana ability is asked: such an ability is planned in
/// sequence (`crate::table::is_planned`), never a plain source.
///
/// [CR 702.177a]: https://yawgatog.com/resources/magic-rules/#R702177a
#[inline]
pub(super) fn used_up<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> bool {
    a.limit() != Limit::None
        && matches!(ability, ObjectAbility::Own(i) if s.ability_used_once(slot, i.get()))
}

/// Records that `ability` of the permanent in `slot`, if it is a mana ability with an activation
/// limit, began to be activated, so it is not activated again (see [CR 702.177a]): "Activate only
/// once."
///
/// [CR 702.177a]: https://yawgatog.com/resources/magic-rules/#R702177a
#[inline]
pub(super) fn mark_used<L: Layout>(
    s: &mut State<L>,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> Result<(), Full> {
    if a.limit() == Limit::None {
        return Ok(());
    }
    mark_limited(s, slot, ability, a)
}

#[cold]
#[inline(never)]
fn mark_limited<L: Layout>(
    s: &mut State<L>,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> Result<(), Full> {
    match ability {
        ObjectAbility::Own(i) => s.mark_limited_use(slot, a.limit(), i.get()),
        ObjectAbility::Granted(_) | ObjectAbility::Merged(..) | ObjectAbility::Lent(..) => Ok(()),
    }
}
