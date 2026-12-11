//! A card's replacement of its own move, read while the card is off the battlefield: "If
//! Darksteel Colossus would be put into a graveyard from anywhere, reveal Darksteel Colossus
//! and shuffle it into its owner's library instead" ([`Replaced::ThisPutInto`]).
//!
//! "From anywhere" names every zone, so the ability works in a hand, a library, a graveyard,
//! exile and on the stack too (see CR 113.6b: "An ability that states which zones it functions
//! in functions only from those zones."). On the battlefield the permanent's ability is found
//! with the other static abilities of permanents ([`super::static_destinations`]). Both are one
//! replacement effect among the others of the move, so its owner chooses between it and, for
//! example, an effect that exiles every card that would be put into a graveyard (see CR 616.1).
//!
//! Implements: none. Finds the moving card's replacement effects for its parent module.

use crate::card::{AbilityKind, ObjectAbility, Replaced, Replacement, Rewrite};
use crate::layout::Layout;
use crate::replacement::event::ReplacementKind;
use crate::state::{State, Zone};
use crate::table::GameTable;

use super::{Destination, Move};

/// Whether the object of `proposal` may have a replacement ability of its own move that works
/// where it is: an object off the battlefield whose face may replace a move. Such an ability
/// is a [`ReplacementKind::MoveChoice`], so this is one AND on the game's table in a game with
/// none, as most games are, even those with other move replacements.
#[inline]
pub(super) fn may_replace<L: Layout>(s: &State<L>, t: &GameTable, proposal: &Move<L>) -> bool {
    t.replaces_any().replaces(ReplacementKind::MoveChoice)
        && proposal.from != Zone::Battlefield
        && own_may_replace(s, t, proposal)
}

/// [`may_replace`] once the game has a card that replaces a move, out of line.
#[cold]
#[inline(never)]
fn own_may_replace<L: Layout>(s: &State<L>, t: &GameTable, proposal: &Move<L>) -> bool {
    s.definition(proposal.slot)
        .may_replace(t)
        .replaces(ReplacementKind::MoveChoice)
}

/// The replacement abilities of the object in `slot`, off the battlefield, that replace its
/// being put into `to` and work in the zone it is in now, each with where it goes instead, in
/// the order of its abilities. A card off the battlefield has the abilities of its face, which
/// no effect of the cards changes there.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "a card off the battlefield has the abilities of the face it has there"
)]
pub(super) fn destinations<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    to: Zone,
) -> impl Iterator<Item = (ObjectAbility, Destination)> + use<L> {
    let from = s.object(slot).zone();
    let face = s.copiable(slot).face(t);
    (face.abilities.iter().enumerate()).filter_map(move |(i, ability)| {
        let applies = ability.kind() == AbilityKind::Replacement
            && ability.zones().contains(from)
            && matches!(
                ability.replacement(),
                Some(&Replacement {
                    replaces: Replaced::ThisPutInto(zone),
                    rewrite: Rewrite::RevealAndShuffleIntoLibrary,
                }) if zone == to
            );
        let index = u8::try_from(i).ok()?;
        if applies {
            crate::coverage::hit(ability);
        }
        applies.then_some((
            ObjectAbility::own(index),
            Destination::SHUFFLED_INTO_LIBRARY,
        ))
    })
}
