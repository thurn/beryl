//! Keeps the controller and facts about the source of a stacked or delayed ability.
//!
//! Implements: none. Stores information about an ability's source for the rules.

use vellum_card::CastingKinds;

use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::reference::Permanent;
use crate::state::{ObjectRef, StackEntry, StackItem, State};
use crate::table::GameTable;

/// An ability's controller, whether its source has transformed, and the costs paid if it
/// triggered on its own cast. The seat occupies the low bit. The upper seven bits hold zero
/// when neither record is present, `TRANSFORMED_CODE` when a permanent's ability saw its
/// source transform, or the packed casting kinds plus one for a cast trigger (whose source
/// is a spell on the stack and never transforms). Without either record, the byte is the
/// seat discriminant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AbilityController(u8);

// The code of every first byte of casting kinds a cast trigger can store stays below the
// code of a transformed source.
const _: () =
    assert!(CastingKinds::MOST_PACKED_WITHOUT_REPLICATE + 1 < AbilityController::TRANSFORMED_CODE);

impl AbilityController {
    const CAST_SHIFT: u32 = 1;
    const TRANSFORMED_CODE: u8 = 0x7f;

    #[inline]
    pub fn seat(self) -> Seat {
        let mask = Seat::BOTH.len().next_power_of_two() - 1;
        Seat::BOTH[usize::from(self.0) & mask]
    }

    /// Remembers the paid costs of the spell this ability triggered on, its own source: the
    /// first byte of its casting kinds ([`CastingKinds::packed`]). Replicate is recorded in the
    /// trigger's information instead.
    #[must_use]
    pub fn with_cast_costs(self, paid: CastingKinds) -> Self {
        debug_assert!(!self.source_has_transformed());
        let code = paid.without_replicate().packed() + 1;
        assert!(code < Self::TRANSFORMED_CODE);
        Self((self.0 & 1) | (code << Self::CAST_SHIFT))
    }

    /// The costs of the cast that created this trigger, still available if the spell leaves.
    pub fn cast_costs(self) -> Option<CastingKinds> {
        let code = self.0 >> Self::CAST_SHIFT;
        if code == 0 || code == Self::TRANSFORMED_CODE {
            None
        } else {
            Some(CastingKinds::from_packed(code - 1))
        }
    }

    fn mark_transformed(&mut self) {
        debug_assert!(self.cast_costs().is_none());
        self.0 = (self.0 & 1) | (Self::TRANSFORMED_CODE << Self::CAST_SHIFT);
    }

    fn source_has_transformed(self) -> bool {
        (self.0 >> Self::CAST_SHIFT) == Self::TRANSFORMED_CODE
    }
}

/// The controller's seat in the low bit, which names only the first two seats: a game of
/// more players cannot record an ability yet.
impl From<Seat> for AbilityController {
    #[inline]
    fn from(seat: Seat) -> Self {
        debug_assert!(
            seat.index() < 2,
            "an ability controller's seat takes one bit"
        );
        Self(seat.get())
    }
}

impl<L: Layout> StackEntry<L> {
    /// Whether its source has transformed since this ability started waiting
    /// (see CR 701.27g).
    pub fn source_has_transformed(&self) -> bool {
        match self.item {
            StackItem::Activated { of } => of.controller.source_has_transformed(),
            StackItem::Triggered { of, .. } => of.controller.source_has_transformed(),
            StackItem::Spell { .. } => false,
        }
    }

    /// Records that this ability's source has transformed (see CR 701.27g).
    pub fn mark_source_transformed(&mut self) {
        match &mut self.item {
            StackItem::Activated { of } => of.controller.mark_transformed(),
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
