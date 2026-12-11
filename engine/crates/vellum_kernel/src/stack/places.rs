//! The places of a stack entry's targets in the order they were chosen.
//!
//! Implements: none. Numbers the targets a stack entry holds.

use crate::layout::{Layout, Queue as _, Small, TargetRow};
use crate::state::State;

use super::{TARGETS, Target};

/// The place of a chosen target in a stack entry's list of them
/// ([`StackEntry::targets`](crate::state::StackEntry::targets)), counting from 0 in the order they were chosen
/// (see [CR 601.2c](https://yawgatog.com/resources/magic-rules/#R6012c)): "The player announces
/// their choice of an appropriate object or player for each target the spell requires."
///
/// It is not the target's [`SpecIx`](vellum_card::SpecIx): one instance of the word "target" may choose several
/// targets or none, so the two count differently, and neither is passed for the other.
///
/// ```compile_fail
/// use vellum_card::SpecIx;
/// use vellum_kernel::state::{ObjectRef, Target, TargetPlace};
///
/// // The first place is not the first instance of the word "target".
/// let target: Target = Target::object(TargetPlace::FIRST, ObjectRef::default());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TargetPlace(u16);

impl TargetPlace {
    /// The place of the first target chosen.
    pub const FIRST: TargetPlace = TargetPlace(0);

    /// The place `place`, counting from 0.
    #[inline]
    pub fn new(place: usize) -> TargetPlace {
        // Each spec index and each spec's maximum number of targets fit in a byte.
        TargetPlace(u16::try_from(place).expect("a target place fits in u16"))
    }

    /// The position in the list.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Each of `targets`, a stack entry's, with its place, in the order they were chosen
/// (see CR 601.2c).
#[inline]
pub fn placed<L: Layout>(
    targets: &[Target<L>],
) -> impl Iterator<Item = (TargetPlace, Target<L>)> + '_ {
    targets
        .iter()
        .enumerate()
        .map(|(i, &target)| (TargetPlace::new(i), target))
}

/// A set of the places of one stack entry's targets. It has no order of its own;
/// [`placed`] gives the targets in the order they were chosen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TargetPlaces<L: Layout = Small>(L::TargetRow<u8, { TARGETS.div_ceil(8) }>);

impl<L: Layout> Default for TargetPlaces<L> {
    #[inline]
    fn default() -> Self {
        Self(L::TargetRow::empty())
    }
}

impl Copy for TargetPlaces<Small> {}

impl<L: Layout> TargetPlaces<L> {
    #[inline]
    pub fn insert(&mut self, place: TargetPlace) {
        *self.0.at_mut(place.index() / 8) |= 1 << (place.index() % 8);
    }

    #[inline]
    pub fn contains(&self, place: TargetPlace) -> bool {
        self.0
            .as_slice()
            .get(place.index() / 8)
            .is_some_and(|byte| byte & (1 << (place.index() % 8)) != 0)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.as_slice().iter().all(|&byte| byte == 0)
    }
}

impl<L: Layout> State<L> {
    /// Changes the target at `at` of the stack entry at `place`, counted from the bottom, to
    /// `target`, as an effect that changes the targets of a spell or ability does (see
    /// [CR 115.7a]): "each target can be changed only to another legal target." The caller
    /// has found `target` legal. A division of damage or counters stays with the place, so
    /// the new target takes the old one's share (see [CR 115.7f]): "When changing targets or
    /// choosing new targets for that spell or ability, the original division can't be
    /// changed."
    ///
    /// # Panics
    /// Panics when there is no entry at `place` or it has no target at `at`.
    ///
    /// [CR 115.7a]: https://yawgatog.com/resources/magic-rules/#R1157a
    /// [CR 115.7f]: https://yawgatog.com/resources/magic-rules/#R1157f
    pub fn set_stack_target(&mut self, place: usize, at: TargetPlace, target: Target<L>) {
        self.stack.as_mut_slice()[place].targets.as_mut_slice()[at.index()] = target;
    }
}
