//! Gift's first ability, the promise: the opponent chosen as the spell is cast, whom its
//! effect, or the enters trigger of the permanent it becomes, names "the chosen player".
//!
//! Implements: CR 702.174a, CR 702.174k
//!
//! [CR 702.174a]: "The first ability is always “As an additional cost to cast this spell, you
//! may choose an opponent.” Paying a spell's gift cost follows the rules for paying additional
//! costs in rules 601.2b and 601.2f–h." The choice to pay it is offered with the spell's other
//! optional costs, as kicker is (`legal::ways`), and recorded in its casting options, so its
//! paid kinds include [`CastingKind::Gift`]. [CR 702.174k]: "If a spell's controller declares
//! the intention to pay a spell's gift cost, that spell's gift was promised."
//!
//! In a game of two the opponent is the only one, and no question is asked. With more players
//! the opponent is the first after the caster in turn order: a game of more than two has no
//! card with gift to ask the question for yet.
//!
//! [CR 702.174a]: https://yawgatog.com/resources/magic-rules/#R702174a
//! [CR 702.174k]: https://yawgatog.com/resources/magic-rules/#R702174k

use crate::card::{CastingKind, CastingOption};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::state::{StackItem, State};
use crate::table::GameTable;
use vellum_kernel::Seat;
use vellum_kernel::memos::Memo;

/// Remembers the opponent promised the gift of the spell just cast, on the spell
/// ([`Memo::GiftTo`]), if its gift cost was paid. Read only in a game with a card whose
/// casting options act as it is cast or resolves (`Capability::CastResolutionTriggers`).
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "the options printed on the face being cast"
)]
pub(super) fn promise<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let StackItem::Spell {
        object,
        controller,
        card,
        face,
        costs,
    } = super::steps::top(s).item
    else {
        return Ok(());
    };
    if costs.is_empty()
        || !costs
            .kinds(t.def(card).face(face))
            .contains(CastingKind::Gift)
    {
        return Ok(());
    }
    debug_assert!(
        t.def(card)
            .face(face)
            .casting
            .contains(&CastingOption::Gift)
    );
    match recipient(s, controller) {
        Some(opponent) => s.remember(object.slot, Memo::GiftTo(opponent)),
        None => Ok(()),
    }
}

/// The opponent of `caster` promised the gift: the next opponent in turn order.
fn recipient<L: Layout>(s: &State<L>, caster: Seat) -> Option<Seat> {
    let opponents = s.opponents_of(caster);
    let mut player = caster;
    for _ in 0..Seat::ALL.len() {
        player = s.next_player(player);
        if opponents.contains(player) {
            return Some(player);
        }
    }
    None
}

/// Has the spell copy in `copy` remember the opponent promised the gift of the spell in
/// `original` (see [CR 707.10]): "A copy of a spell or ability copies both the characteristics
/// of the spell or ability and all decisions made for it, including modes, targets, the value
/// of X, and additional or alternative costs."
///
/// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
#[inline]
pub(crate) fn copy<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    original: L::Slot,
    copy: L::Slot,
) -> Result<(), Full> {
    if !t.can(crate::table::Capability::CastResolutionTriggers) {
        return Ok(());
    }
    match s.gift_to(original) {
        Some(opponent) => s.remember(copy, Memo::GiftTo(opponent)),
        None => Ok(()),
    }
}

/// The opponent promised the gift of the resolving spell in `spell`, read before it moves so
/// the permanent it becomes remembers it too ([`remember`]).
#[inline]
pub(crate) fn promised<L: Layout>(s: &State<L>, t: &GameTable, spell: L::Slot) -> Option<Seat> {
    if t.can(crate::table::Capability::CastResolutionTriggers) {
        s.gift_to(spell)
    } else {
        None
    }
}

/// Has the permanent in `slot`, which a spell whose gift was promised to `opponent` just
/// became, remember it, for its enters trigger's "they" (see CR 702.174b).
#[cold]
#[inline(never)]
pub(crate) fn remember<L: Layout>(
    s: &mut State<L>,
    slot: L::Slot,
    opponent: Seat,
) -> Result<(), Full> {
    match s.permanent_at(slot) {
        Some(permanent) => s.remember(permanent.slot(), Memo::GiftTo(opponent)),
        None => Ok(()),
    }
}
