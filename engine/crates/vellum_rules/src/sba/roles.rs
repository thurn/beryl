//! The Role rule ([CR 303.7a]): "If a permanent has more than one Role controlled by the same
//! player attached to it, each of those Roles except the one with the most recent timestamp is
//! put into its owner's graveyard. This is a state-based action. See rule 704."
//!
//! Implements: CR 303.7a, CR 704.5z
//!
//! [CR 303.7a]: https://yawgatog.com/resources/magic-rules/#R3037a

use crate::bitboard::Bitboard;
use crate::card::Subtype;
use crate::layout::Layout;
use crate::state::State;
use crate::table::GameTable;

/// Adds to `graveyard` the Roles that a later Role of the same controller on the same permanent
/// supersedes ([CR 704.5z]): "If a permanent has more than one Role controlled by the same player
/// attached to it, each of those Roles except the one with the most recent timestamp is put into
/// its owner's graveyard." Roles of different players on one permanent all stay. The caller
/// performs these with the other state-based actions of the check, simultaneously (see
/// CR 704.3). A game none of whose cards is or makes a Role reads nothing; one that can walks
/// the Roles on the battlefield, comparing each with the others, and allocates nothing.
///
/// [CR 704.5z]: https://yawgatog.com/resources/magic-rules/#R7045z
pub(super) fn superseded<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    graveyard: &mut Bitboard<L::Slot>,
) {
    let role = t.subtypes().has(Subtype::Role);
    if !role.possible() {
        return;
    }
    let roles = s
        .permanents()
        .slots()
        .filter(|slot| role.of(s.derived(slot).subtypes) && s.object(slot).attached_to().is_some());
    let later = |slot: L::Slot, other: L::Slot| {
        other != slot
            && s.object(other).attached_to() == s.object(slot).attached_to()
            && s.controller(other) == s.controller(slot)
            && s.object(other).timestamp() > s.object(slot).timestamp()
    };
    *graveyard |= roles.filter(|slot| roles.any(|other| later(slot, other)));
}
