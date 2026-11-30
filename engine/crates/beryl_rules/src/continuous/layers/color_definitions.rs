//! Characteristic-defining color effects.
//!
//! Implements: none. Lists the parent module's first effects in layer 5.

use beryl_card::Layer;
use beryl_kernel::derive::Rederive;

use crate::fixed::Full;
use crate::ids::CardId;
use crate::layout::{Layout, Queue, index};
use crate::state::LayerChange;

use super::{Apply, Applying, Target};

/// Lists color definitions after copy effects have supplied the object's abilities.
/// [CR 613.3](https://yawgatog.com/resources/magic-rules/#R6133): "Within layers 2–6, apply
/// effects from characteristic-defining abilities first".
/// Layer 6 may remove devoid, but layer 5 already set the color ([CR 613.1e], [CR 613.1f]).
///
/// [CR 613.1e]: https://yawgatog.com/resources/magic-rules/#R6131e
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
#[cold]
#[inline(never)]
pub(super) fn list<L: Layout>(
    s: &Rederive<'_, L>,
    list: &mut Option<Applying<L>>,
) -> Result<(), Full> {
    for (at, row) in s.rows().iter().enumerate() {
        if let Some(colors) = row.keywords.color_definition() {
            list.get_or_insert_with(Default::default).push(Apply {
                layer: Layer::ColorDefining,
                target: Target::Position(index::<L>(at)),
                source: L::Card::FIRST,
                change: LayerChange::SetColors(colors),
                ..Apply::default()
            })?;
        }
    }
    Ok(())
}
