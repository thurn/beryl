//! Matches the objects a triggered ability says its event is about.
//!
//! Implements: none. Applies the trigger's subject to the object or objects the event names.

use crate::bitboard::Bitboard;
use crate::card::{Subject, Words};
use crate::filter::{Evaluate, Filter};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{AttackTarget, ObjectRef, State};
use crate::table::GameTable;

/// The subject of a triggered ability, read from the state at the time it triggers.
///
/// A filter is read for the ability's controller through the words of its source or grant.
pub(super) struct MatchSubject<'a, L: Layout> {
    pub(super) state: &'a State<L>,
    pub(super) table: &'a GameTable,
    pub(super) subject: &'a Subject,
    pub(super) source: Option<L::Slot>,
    pub(super) controller: Seat,
}

impl<L: Layout> MatchSubject<'_, L> {
    /// Whether the event's object is the permanent the ability names or an object its filter
    /// accepts. "Another" excludes the source before applying the filter.
    #[expect(
        clippy::inline_always,
        reason = "an outlined subject matcher adds a call to each trigger event arm"
    )]
    #[inline(always)]
    pub(super) fn matches(&self, object: ObjectRef<L>, words: impl FnOnce() -> Words) -> bool {
        let filter = match self.subject {
            Subject::This => {
                return self.source == Some(object.slot) && self.state.is_current(object);
            }
            Subject::AttachedTo => {
                return self.attached_host() == Some(object.slot) && self.state.is_current(object);
            }
            Subject::AttackingYouOrYourPlaneswalkers => {
                return self.state.is_current(object) && self.attacks_controller(object.slot);
            }
            Subject::A(Filter::Any) => return true,
            Subject::A(filter) => filter,
            Subject::Another(filter) => {
                if self.source == Some(object.slot) {
                    return false;
                }
                filter
            }
        };
        self.state.is_current(object)
            && filter.matches(
                self.state,
                self.table,
                object.slot,
                self.controller,
                &words(),
            )
    }

    /// The permanent the source is attached to at the instant the trigger is checked
    /// (see [CR 701.3a]): attaching means to "put it onto that object or player".
    /// Leaves-the-battlefield triggers read this before the move, while the attachment
    /// is still in place (see CR 603.10a).
    ///
    /// [CR 701.3a]: https://yawgatog.com/resources/magic-rules/#R7013a
    #[cold]
    #[inline(never)]
    pub(super) fn attached_host(&self) -> Option<L::Slot> {
        self.source
            .and_then(|slot| self.state.object(slot).attached_to())
    }

    /// Whether the creature in `slot` attacks the ability's controller or a planeswalker they
    /// control (see [CR 506.2]): "During the combat phase of a two-player game, the nonactive
    /// player is the defending player; that player, planeswalkers they control, and battles they
    /// protect may be attacked." A creature whose planeswalker left combat attacks nothing (see
    /// CR 506.4c).
    ///
    /// [CR 506.2]: https://yawgatog.com/resources/magic-rules/#R5062
    #[cold]
    #[inline(never)]
    fn attacks_controller(&self, slot: L::Slot) -> bool {
        match self.state.object(slot).attack_target() {
            Some(AttackTarget::Player(player)) => player == self.controller,
            Some(AttackTarget::Planeswalker(walker)) => {
                self.state.controller(walker) == self.controller
            }
            Some(AttackTarget::Removed) | None => false,
        }
    }

    /// How many of the event's objects the subject accepts. "One or more" triggers once,
    /// with the number of matching permanents.
    pub(super) fn count(&self, mut objects: Bitboard<L::Slot>, words: &Words) -> u32 {
        let filter = match self.subject {
            Subject::A(filter) => filter,
            Subject::Another(filter) => {
                if let Some(slot) = self.source {
                    objects.remove(slot);
                }
                filter
            }
            Subject::This | Subject::AttachedTo | Subject::AttackingYouOrYourPlaneswalkers => {
                unreachable!("the card table refuses a single subject for a set of objects")
            }
        };
        self.state
            .permanents_in(objects)
            .slots()
            .filter(|slot| filter.matches(self.state, self.table, slot, self.controller, words))
            .count()
    }
}
