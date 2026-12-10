//! The objects a delayed triggered ability carries across resolutions.
//! Implements: none. Stores the objects carried by delayed abilities.

use std::hash::{Hash, Hasher};
use std::num::NonZeroU16;

use crate::bitboard::Bitboard;
use crate::fit::{Misfit, room};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Number as _, Queue, Small, UnsignedNumber as _, index};
use crate::relayout::{Relayout, number};
use crate::stack::{AbilityTarget, StackItem};
use crate::stacks::{StackedSet, TokenMultiplicity};
use crate::state::{AbilityRef, ObjectRef, State, TriggeredAbility};

pub(crate) const CARRIED_OBJECTS: usize = 16;

/// The first of the subject codes a layout reserves for a replicated cast, one per seat, at
/// the top of its index type: 254 and 255 in [`Small`], from 65,530 in [`crate::Large`].
const fn replicated<L: Layout>() -> usize {
    (1 << (8 * size_of::<L::Index>())) - L::Slot::PLAYERS
}

/// The first of the subject codes a layout reserves for a trigger whose amount is the place
/// of a stack entry, one per seat, just below the replicated codes: 252 and 253 in [`Small`].
/// Every code from here up is reserved, and group handles stay below it.
const fn stack_ref<L: Layout>() -> usize {
    replicated::<L>() - L::Slot::PLAYERS
}

/// Subject `subject` of layout `L` as layout `M`'s code for the same seat, reserved code or
/// carried group. Groups are numbered from the first code past the seats, so a group keeps
/// its place in the order when the number of seats changes.
fn subject_in<L: Layout, M: Layout>(subject: usize) -> usize {
    let seats = L::Slot::PLAYERS;
    if subject < seats {
        subject
    } else if subject >= replicated::<L>() {
        replicated::<M>() + (subject - replicated::<L>())
    } else if subject >= stack_ref::<L>() {
        stack_ref::<M>() + (subject - stack_ref::<L>())
    } else {
        subject - seats + M::Slot::PLAYERS
    }
}

/// An ability waiting for its trigger event. Its turn restriction occupies the space that
/// a queued [`crate::state::PendingTrigger`] uses to record captured wording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DelayedTrigger<L: Layout = Small> {
    pub of: AbilityRef<L, TriggeredAbility>,
    pub info: TriggerInfo<L>,
    /// The only turn in which the event can fire this ability, if specified.
    pub turn: Option<NonZeroU16>,
}

impl<L: Layout> DelayedTrigger<L> {
    /// Its source and the object the ability carries, if any.
    pub fn object_references(&self) -> impl Iterator<Item = ObjectRef<L>> {
        [self.of.source, self.info.object].into_iter().flatten()
    }
}

impl<L: Layout> Relayout for DelayedTrigger<L> {
    type In<M: Layout> = DelayedTrigger<M>;

    fn relayout<M: Layout>(&self) -> DelayedTrigger<M> {
        DelayedTrigger {
            of: self.of.relayout(),
            info: self.info.relayout(),
            turn: self.turn,
        }
    }
}

/// What a triggered ability triggered on: the object and player the event involved, and an
/// amount. A delayed ability can instead carry a group of objects to use when it resolves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TriggerInfo<L: Layout = Small> {
    pub object: Option<ObjectRef<L>>,
    /// The seat of the player involved, a reserved seat code for a replicated cast or a named
    /// stack entry, or the handle of a carried group. Seats come first, the reserved codes are
    /// the top two [`SlotId::PLAYERS`] values of the index type, and group handles are the
    /// values between. A trigger that carries a group has no player from the event.
    pub subject: L::Index,
    /// The event's amount, or the chapter number for a Saga chapter trigger.
    pub amount: L::Count,
}

// Every stack entry and waiting trigger holds one, so a new trigger says which of the object,
// player and amount it fills rather than adding a field.
const _: () = assert!(size_of::<TriggerInfo<crate::layout::Small>>() == 6);

impl<L: Layout> TriggerInfo<L> {
    #[inline]
    pub fn new(object: Option<ObjectRef<L>>, player: Seat, amount: L::Count) -> Self {
        Self {
            object,
            subject: index::<L>(player.index()),
            amount,
        }
    }

    #[inline]
    pub fn player(self) -> Seat {
        let subject = Into::<usize>::into(self.subject);
        if subject < L::Slot::PLAYERS {
            Seat::ALL[subject]
        } else if let Some(seat) = subject.checked_sub(replicated::<L>()) {
            Seat::ALL[seat]
        } else if let Some(seat) = subject.checked_sub(stack_ref::<L>()) {
            Seat::ALL[seat]
        } else {
            Seat::P0
        }
    }

    /// Records that this ability triggered on its source's cast with replicate paid
    /// (see [CR 702.56a](https://yawgatog.com/resources/magic-rules/#R70256a)):
    /// "When you cast this spell, if a replicate cost was paid for it, copy it for each time
    /// its replicate cost was paid."
    #[must_use]
    pub fn with_replicate_paid(mut self) -> Self {
        debug_assert!(!self.carries_group());
        self.subject = index::<L>(replicated::<L>() + self.player().index());
        self
    }

    #[inline]
    pub fn replicate_paid(self) -> bool {
        Into::<usize>::into(self.subject) >= replicated::<L>()
    }

    #[inline]
    pub fn carries_group(self) -> bool {
        (L::Slot::PLAYERS..stack_ref::<L>()).contains(&self.subject.into())
    }

    /// Records the place, counted from the bottom, of the stack entry the trigger names, as a
    /// ward trigger names the spell or ability that targeted its permanent. A stack ability is
    /// no object, so it is known by its place (see [CR 113.7a]): "Once activated or triggered,
    /// an ability exists on the stack independently of its source." The amount holds the
    /// place plus one, so that zero says the entry has left the stack.
    ///
    /// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
    #[must_use]
    pub fn with_stack_entry(mut self, place: usize) -> Self {
        debug_assert!(!self.carries_group() && !self.replicate_paid());
        self.subject = index::<L>(stack_ref::<L>() + self.player().index());
        self.amount = L::Count::saturating_from_usize(place + 1);
        self
    }

    /// The stack entry the trigger names ([`Self::with_stack_entry`]), if it names one.
    #[inline]
    pub fn stack_entry(self) -> Option<AbilityTarget> {
        if !(stack_ref::<L>()..replicated::<L>()).contains(&self.subject.into()) {
            return None;
        }
        Some(match self.amount.to_usize() {
            0 => AbilityTarget::Gone,
            n => AbilityTarget::At(n - 1),
        })
    }

    /// The same trigger after the entry at `removed` left the stack from below the top, with
    /// the arithmetic of [`crate::stack::Target`]'s: a named entry that left is gone, and one
    /// above it is one place lower.
    #[inline]
    #[must_use]
    pub fn after_removal(mut self, removed: usize) -> Self {
        match self.stack_entry() {
            Some(AbilityTarget::At(place)) if place == removed => self.amount = L::Count::ZERO,
            Some(AbilityTarget::At(place)) if place > removed => {
                self.amount = L::Count::saturating_from_usize(place);
            }
            _ => {}
        }
        self
    }

    /// The same trigger after an entry was inserted at `at`: a named entry at or above that
    /// place is one place higher.
    #[inline]
    #[must_use]
    pub fn after_insertion(mut self, at: usize) -> Self {
        if let Some(AbilityTarget::At(place)) = self.stack_entry()
            && place >= at
        {
            self.amount = L::Count::saturating_from_usize(place + 2);
        }
        self
    }
}

impl<L: Layout> Hash for TriggerInfo<L> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.object.hash(h);
        self.player().hash(h);
        self.amount.hash(h);
        if Into::<usize>::into(self.subject) >= L::Slot::PLAYERS {
            self.subject.hash(h);
        }
    }
}

impl<L: Layout> Relayout for TriggerInfo<L> {
    type In<M: Layout> = TriggerInfo<M>;

    fn relayout<M: Layout>(&self) -> TriggerInfo<M> {
        TriggerInfo {
            object: self.object.map(|r| r.relayout()),
            subject: index::<M>(subject_in::<L, M>(self.subject.into())),
            amount: number(self.amount),
        }
    }
}

/// One member of a carried group. The same group follows the trigger from the delayed
/// queue to the waiting queue to the stack. Copies of the ability refer to the same group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct CarriedObject<L: Layout> {
    group: L::Index,
    pub(crate) object: ObjectRef<L>,
}

impl<L: Layout> Relayout for CarriedObject<L> {
    type In<M: Layout> = CarriedObject<M>;

    fn relayout<M: Layout>(&self) -> CarriedObject<M> {
        CarriedObject {
            group: index::<M>(subject_in::<L, M>(self.group.into())),
            object: self.object.relayout(),
        }
    }
}

impl<L: Layout> State<L> {
    /// Creates one delayed ability and captures the current incarnation of every given object.
    /// See [CR 603.7]: "An effect may create a delayed triggered ability that can do something
    /// at a later time." See [CR 603.7c]: "A delayed triggered ability that refers to a
    /// particular object still affects it even if the object changes characteristics."
    ///
    /// [CR 603.7]: https://yawgatog.com/resources/magic-rules/#R6037
    /// [CR 603.7c]: https://yawgatog.com/resources/magic-rules/#R6037c
    #[inline]
    pub fn delay_trigger(
        &mut self,
        of: AbilityRef<L, TriggeredAbility>,
        amount: L::Count,
        mut objects: Bitboard<L::Slot>,
        turn: Option<NonZeroU16>,
    ) -> Result<(), Full> {
        if L::Multiplicity::SUPPORTED && self.stacked.intersects(objects) {
            // A delayed ability must follow each token's own identity if its former
            // stackmates move or change (see CR 603.7c).
            for slot in (self.stacked.as_bitboard() & objects).iter() {
                while self.multiplicity(slot) > 1 {
                    objects.insert(self.split_token_stack(slot, 1)?);
                }
            }
        }
        let mut trigger = DelayedTrigger {
            of,
            info: TriggerInfo {
                amount,
                ..TriggerInfo::default()
            },
            turn,
        };
        let mut slots = objects.iter();
        if let Some(slot) = slots.next() {
            if slots.next().is_some() {
                return self.delay_group(trigger, objects);
            }
            trigger.info.object = Some(self.object_ref(slot));
        }
        self.delayed.push(trigger)
    }

    #[cold]
    #[inline(never)]
    fn delay_group(
        &mut self,
        mut trigger: DelayedTrigger<L>,
        objects: Bitboard<L::Slot>,
    ) -> Result<(), Full> {
        let group = (L::Slot::PLAYERS..stack_ref::<L>())
            .map(index::<L>)
            .find(|&group| !self.carried_objects.iter().any(|row| row.group == group))
            .ok_or(Full::here())?;
        trigger.info.subject = group;
        let previous_len = self.carried_objects.len();
        let added = objects.iter().try_for_each(|slot| {
            self.carried_objects.push(CarriedObject {
                group,
                object: self.object_ref(slot),
            })
        });
        let result = added.and_then(|()| self.delayed.push(trigger));
        if result.is_err() {
            while self.carried_objects.len() > previous_len {
                self.carried_objects.pop();
            }
        }
        result
    }

    /// The objects the trigger carries that are still in the same zone and incarnation.
    #[cold]
    #[inline(never)]
    pub fn carried_group(&self, info: TriggerInfo<L>) -> Bitboard<L::Slot> {
        self.carried_objects
            .iter()
            .filter(|row| row.group == info.subject && self.is_current(row.object))
            .fold(Bitboard::EMPTY, |all, row| {
                all | self.exiled_together(row.object.slot)
            })
    }

    /// Discards groups whose abilities are gone. Called at priority, after resolution, so
    /// the groups of popped entries are kept while those entries are still resolving.
    #[cold]
    #[inline(never)]
    pub(crate) fn forget_unnamed_carried_objects(&mut self) {
        self.carried_objects.retain(|row| {
            let refers = |info: &TriggerInfo<L>| info.subject == row.group;
            self.delayed
                .iter()
                .map(|tr| &tr.info)
                .chain(self.triggers.iter().map(|tr| &tr.info))
                .any(refers)
                || self
                    .stack
                    .iter()
                    .any(|entry| entry.info().is_some_and(refers))
        });
    }

    /// Repairs the stack places that triggered abilities name ([`TriggerInfo::stack_entry`])
    /// after the entry at `place` left the stack, or, with `inserted`, after one was inserted
    /// there. Only triggers on the stack above it and those waiting for it can name it.
    pub(crate) fn repair_stack_entries(&mut self, place: usize, inserted: bool) {
        let repair = |info: &mut TriggerInfo<L>| {
            if info.stack_entry().is_some() {
                *info = if inserted {
                    info.after_insertion(place)
                } else {
                    info.after_removal(place)
                };
            }
        };
        let from = if inserted { place + 1 } else { place };
        for entry in self.stack.as_mut_slice().iter_mut().skip(from) {
            if let StackItem::Triggered { info, .. } = &mut entry.item {
                repair(info);
            }
        }
        for waiting in self.triggers.as_mut_slice() {
            repair(&mut waiting.info);
        }
    }

    pub(crate) fn carried_objects_fit<M: Layout>(&self) -> Result<(), Misfit> {
        room(
            "the objects carried by delayed abilities",
            self.carried_objects.len(),
            <M::Queue<CarriedObject<M>, CARRIED_OBJECTS> as Queue<CarriedObject<M>>>::CAPACITY,
        )?;
        for row in self.carried_objects.iter() {
            let group = subject_in::<L, M>(row.group.into());
            if group >= stack_ref::<M>() {
                return Err(Misfit::IndexTooWide { index: group });
            }
            if row.object.slot.to::<M::Slot>().is_none() {
                return Err(Misfit::PoolTooSmall {
                    slots: M::Slot::COUNT - M::Slot::POOL,
                });
            }
        }
        Ok(())
    }
}
