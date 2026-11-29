//! The abilities granted by keyword counters, in the same order as other layer 6 changes.
//!
//! Implements: none. Lists the layer 6 effects of counters under CR 122.1b.

use beryl_kernel::derive::Rederive;

use super::{Apply, Applying, Target};
use crate::card::Layer;
use crate::fixed::Full;
use crate::ids::CardId;
use crate::layout::{Layout, Queue, index};
use crate::state::LayerChange;

/// Lists each keyword counter on a permanent (see [CR 122.1b]): "A keyword counter on a
/// permanent or on a card in a zone other than the battlefield causes that object to gain
/// that keyword." Layer 6 applies the grant at the counter's timestamp (see CR 613.1f,
/// see CR 613.7c), so removing abilities can remove the keyword without removing the counter.
///
/// [CR 122.1b]: https://yawgatog.com/resources/magic-rules/#R1221b
#[cold]
#[inline(never)]
pub(super) fn list<L: Layout>(
    s: &Rederive<'_, L>,
    list: &mut Option<Applying<L>>,
) -> Result<(), Full> {
    for (slot, keywords, timestamp) in s.keyword_counters() {
        let Some(position) = s.battlefield_position(slot) else {
            continue;
        };
        list.get_or_insert_with(Default::default).push(Apply {
            layer: Layer::Ability,
            timestamp,
            order: 0,
            part: 0,
            target: Target::Position(index::<L>(position)),
            source: L::Card::FIRST,
            change: LayerChange::AddKeywords(keywords),
            from: None,
            grant_source: None,
            parts: 1,
        })?;
    }
    Ok(())
}
