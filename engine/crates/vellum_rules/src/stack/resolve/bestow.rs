//! A bestowed Aura spell whose target is illegal as it begins resolving.
//!
//! Implements: CR 702.103e

use crate::card::FaceIx;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::state::{StackEntry, StackItem, State};
use crate::table::GameTable;

/// Resolves the bestowed Aura spell of `entry`, whose target is illegal, as the creature
/// spell of its printed face, entering attached to nothing ([CR 702.103e]): "As a bestowed
/// Aura spell begins resolving, if its target is illegal, it ceases to be bestowed and the
/// effect making it an Aura spell ends. It continues resolving as a creature spell." It is not
/// countered, as another Aura spell with an illegal target is (see CR 608.2b).
///
/// [CR 702.103e]: https://yawgatog.com/resources/magic-rules/#R702103e
#[cold]
#[inline(never)]
pub(super) fn resolve_as_creature<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
) -> Result<(), Full> {
    let mut creature = entry.clone();
    if let StackItem::Spell { face, .. } = &mut creature.item {
        *face = FaceIx::FRONT;
    }
    creature.targets.clear();
    super::enter_battlefield(s, t, sink, &creature)
}
