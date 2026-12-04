//! The list of effects one recompute of the layers applies.
//!
//! Implements: none. Storage for the layer effects in the parent module.

use super::Apply;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};

/// How many effects the list holds before it moves to its full size: more than most boards
/// have.
const FEW: usize = 16;

/// The most effects one recompute applies in a fixed layout: one for each effect of the
/// Effects store ([`crate::state::EFFECTS`], 64 in a fixed layout), each part of a static
/// ability that changes characteristics, and each keyword counter grant. More is [`Full`],
/// and the game then stalls into a layout whose list grows.
const MANY: usize = 192;

/// The effects one recompute applies. It starts with room for [`FEW`] and moves to room
/// for [`MANY`] when they do not fit. A fixed layout's list fills each place it makes, and
/// most recomputes with an effect apply a few: making the full list for each of them cost
/// more than applying the effects did.
pub(super) enum Applying<L: Layout> {
    Few(L::Queue<Apply<L>, FEW>),
    Many(L::Queue<Apply<L>, MANY>),
}

impl<L: Layout> Default for Applying<L> {
    fn default() -> Self {
        Applying::Few(Default::default())
    }
}

impl<L: Layout> Applying<L> {
    /// Adds `a`, moving the effects to the full list if the small one is full. [`Full`] if
    /// the full list is.
    pub(super) fn push(&mut self, a: Apply<L>) -> Result<(), Full> {
        let few = match self {
            Applying::Many(many) => return many.push(a),
            Applying::Few(few) => few,
        };
        if few.len() < <L::Queue<Apply<L>, FEW> as Queue<Apply<L>>>::CAPACITY {
            return few.push(a);
        }
        let mut many: L::Queue<Apply<L>, MANY> = Default::default();
        for &listed in few.as_slice() {
            // The full list has room for more than the small one held.
            many.push_bounded(listed);
        }
        let pushed = many.push(a);
        *self = Applying::Many(many);
        pushed
    }

    pub(super) fn as_slice(&self) -> &[Apply<L>] {
        match self {
            Applying::Few(few) => few.as_slice(),
            Applying::Many(many) => many.as_slice(),
        }
    }

    pub(super) fn as_mut_slice(&mut self) -> &mut [Apply<L>] {
        match self {
            Applying::Few(few) => few.as_mut_slice(),
            Applying::Many(many) => many.as_mut_slice(),
        }
    }

    pub(super) fn iter(&self) -> std::slice::Iter<'_, Apply<L>> {
        self.as_slice().iter()
    }
}
