//! Keeps the controller and facts about the source of a stacked or delayed ability.
//!
//! Implements: none. Stores information about an ability's source for the rules.

use vellum_card::CastingKinds;

use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue, Small, index};
use crate::reference::Permanent;
use crate::relayout::Relayout;
use crate::state::{ObjectRef, StackEntry, StackItem, State};
use crate::table::GameTable;

/// An ability's controller, whether its source has transformed, and the costs paid if it
/// triggered on its own cast. The seat occupies the low bits: one in [`crate::Small`], whose
/// two seats make the value the byte it has always been, and three in [`crate::Large`], for
/// six seats. The seven bits above the seat hold zero when neither record is present,
/// `TRANSFORMED_CODE` when a permanent's ability saw its source transform, or the packed
/// casting kinds plus one for a cast trigger (whose source is a spell on the stack and never
/// transforms). Without either record, the value is the seat discriminant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AbilityController<L: Layout = Small>(L::Index);

// The code of every first byte of casting kinds a cast trigger can store stays below the
// code of a transformed source.
const _: () = assert!(
    (CastingKinds::MOST_PACKED_WITHOUT_REPLICATE as usize) + 1
        < AbilityController::<Small>::TRANSFORMED_CODE
);

impl<L: Layout> AbilityController<L> {
    /// How many low bits name the seat: enough for every seat of the layout.
    const SEAT_BITS: u32 = L::Slot::PLAYERS.next_power_of_two().trailing_zeros();
    const SEAT_MASK: usize = (1 << Self::SEAT_BITS) - 1;
    const TRANSFORMED_CODE: usize = 0x7f;

    #[inline]
    fn bits(self) -> usize {
        self.0.into()
    }

    #[inline]
    fn code(self) -> usize {
        self.bits() >> Self::SEAT_BITS
    }

    #[inline]
    fn with_code(self, code: usize) -> Self {
        Self(index::<L>(
            (self.bits() & Self::SEAT_MASK) | (code << Self::SEAT_BITS),
        ))
    }

    #[inline]
    pub fn seat(self) -> Seat {
        Seat::ALL[self.bits() & Self::SEAT_MASK]
    }

    /// Remembers the paid costs of the spell this ability triggered on, its own source: the
    /// first byte of its casting kinds ([`CastingKinds::packed`]). Replicate is recorded in the
    /// trigger's information instead.
    #[must_use]
    pub fn with_cast_costs(self, paid: CastingKinds) -> Self {
        debug_assert!(!self.source_has_transformed());
        let code = usize::from(paid.without_replicate().packed()) + 1;
        assert!(code < Self::TRANSFORMED_CODE);
        self.with_code(code)
    }

    /// The costs of the cast that created this trigger, still available if the spell leaves.
    pub fn cast_costs(self) -> Option<CastingKinds> {
        let code = self.code();
        if code == 0 || code == Self::TRANSFORMED_CODE {
            None
        } else {
            u8::try_from(code - 1).ok().map(CastingKinds::from_packed)
        }
    }

    fn mark_transformed(&mut self) {
        debug_assert!(self.cast_costs().is_none());
        *self = self.with_code(Self::TRANSFORMED_CODE);
    }

    fn source_has_transformed(self) -> bool {
        self.code() == Self::TRANSFORMED_CODE
    }
}

impl<L: Layout> From<Seat> for AbilityController<L> {
    #[inline]
    fn from(seat: Seat) -> Self {
        Self(index::<L>(seat.index()))
    }
}

/// The same seat and record, with the seat in as many bits as layout `M` gives it.
impl<L: Layout> Relayout for AbilityController<L> {
    type In<M: Layout> = AbilityController<M>;

    fn relayout<M: Layout>(&self) -> AbilityController<M> {
        AbilityController::<M>::from(self.seat()).with_code(self.code())
    }
}

impl<L: Layout> StackEntry<L> {
    /// Whether its source has transformed since this ability started waiting
    /// (see CR 701.27g).
    pub fn source_has_transformed(&self) -> bool {
        match self.item {
            StackItem::Activated { of, .. } => of.controller.source_has_transformed(),
            StackItem::Triggered { of, .. } => of.controller.source_has_transformed(),
            StackItem::Spell { .. } => false,
        }
    }

    /// Records that this ability's source has transformed (see CR 701.27g).
    pub fn mark_source_transformed(&mut self) {
        match &mut self.item {
            StackItem::Activated { of, .. } => of.controller.mark_transformed(),
            StackItem::Triggered { of, .. } => of.controller.mark_transformed(),
            StackItem::Spell { .. } => {}
        }
    }
}

impl<L: Layout> State<L> {
    /// Records a transform for the abilities already waiting on the same permanent.
    /// See [CR 701.27g]: "the permanent does so only if it hasn’t transformed or converted
    /// since the ability was put onto the stack." A delayed ability counts from creation.
    ///
    /// [CR 701.27g]: https://yawgatog.com/resources/magic-rules/#R70127g
    pub(crate) fn mark_source_transformed(&mut self, t: &GameTable, permanent: Permanent<L>) {
        let source = Some(ObjectRef::from(permanent));
        for entry in self.stack.as_mut_slice() {
            if entry.source() == source {
                entry.mark_source_transformed();
            }
        }
        for trigger in self.delayed.as_mut_slice() {
            if trigger.of.source == source {
                trigger.of.controller.mark_transformed();
            }
        }
        for trigger in self.triggers.as_mut_slice() {
            let of = trigger.of;
            if of.source == source
                && of
                    .ability
                    .of_face(t.def(of.card).face(of.face))
                    .trigger()
                    .is_some_and(|trigger| trigger.delayed)
            {
                trigger.of.controller.mark_transformed();
            }
        }
    }
}
