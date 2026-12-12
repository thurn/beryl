//! Special actions taken from the hand: plot, foretell and suspend.
//!
//! Each is an activated ability of its card that works in the hand
//! ([`vellum_card::OfKind::SpecialAction`]), so the scan that offers cycling at priority offers
//! it too, with its timing. Its cost is paid by the machine that pays for activations, with
//! the ability on the stack meanwhile; once the cost is paid, its effect happens at once and
//! the ability never resolves, and the player who took it keeps priority.
//!
//! Implements: CR 116.2h, CR 116.2k

use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::{AbilityRef, StackEntry, StackItem, State, Zone};
use crate::table::GameTable;

/// Whether `entry`, on the stack while its cost is paid, is a special action, which doesn't
/// use the stack (see [CR 116.1]): "Special actions are actions a player may take when they
/// have priority that don't use the stack."
///
/// [CR 116.1]: https://yawgatog.com/resources/magic-rules/#R1161
#[inline]
pub(crate) fn is_special_action<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
) -> bool {
    // A special action's card stays in its owner's hand until its effect exiles it: most
    // activations are of permanents, which the zone tells apart before the ability is read.
    matches!(
        entry.item,
        StackItem::Activated { of: AbilityRef { source: Some(source), .. }, .. }
            if s.object(source.slot).zone() == Zone::Hand
    ) && entry
        .ability_in(t)
        .is_some_and(vellum_card::Ability::is_special_action)
}

/// Takes the special action whose cost `player` has just paid: its effect happens now, and
/// `player` receives priority again.
///
/// Foretelling is one ([CR 116.2h]): "A player who has a card with foretell in their hand may
/// pay {2} and exile that card face down. This is a special action. A player may take this
/// action any time they have priority during their turn." So is plotting ([CR 116.2k]): "A
/// player who has a card with plot in their hand may exile that card. This is a special
/// action. A player can take this action any time they have priority during their own turn
/// while the stack is empty." Then the player gets priority back (see [CR 116.3]): "If a
/// player takes a special action, that player receives priority afterward."
///
/// [CR 116.2h]: https://yawgatog.com/resources/magic-rules/#R1162h
/// [CR 116.2k]: https://yawgatog.com/resources/magic-rules/#R1162k
/// [CR 116.3]: https://yawgatog.com/resources/magic-rules/#R1163
#[cold]
#[inline(never)]
pub(crate) fn take<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
) -> Result<(), Full> {
    crate::stack::resolve::immediate::carry_out_top(s, t, sink)?;
    s.give_priority(player);
    Ok(())
}
