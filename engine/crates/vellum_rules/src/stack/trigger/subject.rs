//! Matches the objects a triggered ability says its event is about.
//!
//! Implements: none. Applies the trigger's subject to the object or objects the event names.

use crate::bitboard::Bitboard;
use crate::card::{Subject, Words};
use crate::filter::{Evaluate, Filter};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{AttackTarget, ObjectRef, State};
use crate::table::GameTable;
use vellum_kernel::Number as _;
use vellum_kernel::stacks::TokenMultiplicity as _;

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
            Subject::Carried(_) => return false,
            Subject::A(Filter::Any) => return true,
            Subject::A(filter) => filter,
            Subject::Another(filter) => {
                if self.source == Some(object.slot)
                    && (!L::Multiplicity::SUPPORTED || self.state.multiplicity(object.slot) <= 1)
                {
                    return false;
                }
                filter
            }
            Subject::ThisOr(filter) => {
                if self.source == Some(object.slot) {
                    return self.state.is_current(object);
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

    /// [`MatchSubject::matches`] for the spell of a cast, in a game where a cast trigger's
    /// filter may compare the spell's mana value with an amount ([`Filter::ManaValueIs`]). The
    /// amount is read now, for the ability's source, as the spell is cast (see [CR 603.2]):
    /// "Whenever a game event or game state matches a triggered ability's trigger event, that
    /// ability automatically triggers." Nothing reads it again: a counter put on the source
    /// after the trigger changes nothing, unlike an intervening "if" (see CR 603.4).
    ///
    /// [CR 603.2]: https://yawgatog.com/resources/magic-rules/#R6032
    #[cold]
    #[inline(never)]
    pub(super) fn matches_cast(
        &self,
        spell: ObjectRef<L>,
        words: impl FnOnce() -> Words,
    ) -> Result<bool, Full> {
        let (Subject::A(filter) | Subject::Another(filter)) = self.subject else {
            return Ok(self.matches(spell, words));
        };
        let Some(amount) = filter.reads_amount() else {
            return Ok(self.matches(spell, words));
        };
        if (self.source == Some(spell.slot) && matches!(self.subject, Subject::Another(_)))
            || !self.state.is_current(spell)
        {
            return Ok(false);
        }
        let words = words();
        let x = match self.source {
            Some(source) => {
                let count = crate::interpret::counted_amount_through(
                    self.state, self.table, source, *amount, words,
                )?;
                u32::try_from(count.to_i64()).unwrap_or(0)
            }
            None => 0,
        };
        Ok(filter.matches_x(
            self.state,
            self.table,
            spell.slot,
            self.controller,
            &words,
            x,
        ))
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

    /// Whether the creature in `slot` attacks the ability's controller, a planeswalker they
    /// control or a battle they protect (see [CR 506.2]): "During the combat phase of a two-player game, the nonactive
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
            Some(AttackTarget::Battle(battle)) => {
                self.state.protector(battle) == Some(self.controller)
            }
            Some(AttackTarget::Removed) | None => false,
        }
    }

    /// How many of the event's objects the subject accepts. "One or more" triggers once,
    /// with the number of matching permanents.
    pub(super) fn count(&self, mut objects: Bitboard<L::Slot>, words: &Words) -> u64 {
        let filter = match self.subject {
            Subject::A(filter) => filter,
            Subject::Another(filter) => {
                if let Some(slot) = self.source {
                    objects.remove(slot);
                }
                filter
            }
            Subject::ThisOr(filter) => {
                let this = self
                    .source
                    .filter(|&slot| objects.contains(slot))
                    .map_or(0, |slot| {
                        objects.remove(slot);
                        self.state.count_objects(Bitboard::single(slot))
                    });
                let others = self.state.permanents_in(objects).slots().filter(|slot| {
                    filter.matches(self.state, self.table, slot, self.controller, words)
                });
                return this + self.state.count_objects(others);
            }
            Subject::This
            | Subject::AttachedTo
            | Subject::Carried(_)
            | Subject::AttackingYouOrYourPlaneswalkers => {
                unreachable!("the card table refuses a single subject for a set of objects")
            }
        };
        let matching =
            self.state.permanents_in(objects).slots().filter(|slot| {
                filter.matches(self.state, self.table, slot, self.controller, words)
            });
        self.state.count_objects(matching)
    }
}
