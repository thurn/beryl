//! Effects from the state's stores that apply independently of a static ability.
//!
//! Implements: none. Lists resolved continuous effects and keyword counter grants for CR 613.

use beryl_kernel::derive::Rederive;

use super::{Apply, Applying, Target};
use crate::fixed::Full;
use crate::ids::CardId;
use crate::layout::{Layout, Queue, index};
use crate::state::{GrantSource, LayerChange, Permanents, Zone};
use crate::table::{Capability, GameTable};

/// Lists all changes from the state stores alongside static abilities in the same queue.
/// Use each change's layer and the timestamp of the effect or counter that supplied it
/// (see CR 613.7).
#[inline]
pub(super) fn list<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    list: &mut Option<Applying<L>>,
) -> Result<(), Full> {
    let listed = list_resolved(s, list);
    if t.can(Capability::KeywordCounters) {
        listed.and(list_counters(s, list))
    } else {
        listed
    }
}

/// Lists the continuous effects of resolved spells and abilities that change a permanent
/// on the battlefield now, for [`super::recompute`] to apply with the static abilities' in layer
/// and timestamp order. The kernel has ended those on objects that left their zone.
///
/// An effect is one entry, whether it changes one permanent or a set of them: the list is
/// as long as the effects are many, whatever the size of a set. [`Full`] if one had no
/// place.
#[inline]
fn list_resolved<L: Layout>(
    s: &Rederive<'_, L>,
    list: &mut Option<Applying<L>>,
) -> Result<(), Full> {
    let mut listed = Ok(());
    for (effect, (e, on, change)) in s.layer_effects().enumerate() {
        let target = match on {
            Permanents::One(object) => {
                let slot = object.slot;
                if s.object(slot).zone() != Zone::Battlefield {
                    continue;
                }
                let Some(position) = s.battlefield_position(slot) else {
                    continue;
                };
                Target::Position(index::<L>(position))
            }
            // One effect on the permanents it locked in, with its one timestamp
            // (see [CR 613.7](https://yawgatog.com/resources/magic-rules/#R6137)); the members
            // are read as it applies.
            Permanents::Set(set) => Target::Set(set),
        };
        let grant_source = matches!(change, LayerChange::Grant(..))
            .then(|| GrantSource::Effect(index::<L>(effect)));
        let pushed = push(list, e.timestamp, target, e.source, change, grant_source);
        listed = listed.and(pushed);
    }
    listed
}

/// Lists each keyword counter on a permanent (see [CR 122.1b]): "A keyword counter on a
/// permanent or on a card in a zone other than the battlefield causes that object to gain
/// that keyword." Layer 6 applies the grant at the counter's timestamp (see CR 613.1f,
/// see CR 613.7c), so removing abilities can remove the keyword without removing the counter.
///
/// [CR 122.1b]: https://yawgatog.com/resources/magic-rules/#R1221b
#[cold]
#[inline(never)]
fn list_counters<L: Layout>(
    s: &Rederive<'_, L>,
    list: &mut Option<Applying<L>>,
) -> Result<(), Full> {
    for (slot, keywords, timestamp) in s.keyword_counters() {
        let Some(position) = s.battlefield_position(slot) else {
            continue;
        };
        push::<L>(
            list,
            timestamp,
            Target::Position(index::<L>(position)),
            L::Card::FIRST,
            LayerChange::AddKeywords(keywords),
            None,
        )?;
    }
    Ok(())
}

/// A change from a store took effect when it was recorded. It has no static ability whose
/// existence must be checked as its layer applies (see CR 611.2 and CR 613.6).
#[inline]
fn push<L: Layout>(
    list: &mut Option<Applying<L>>,
    timestamp: u16,
    target: Target<L>,
    source: L::Card,
    change: LayerChange<L>,
    grant_source: Option<GrantSource<L>>,
) -> Result<(), Full> {
    list.get_or_insert_with(Default::default).push(Apply {
        layer: change.layer(),
        timestamp,
        order: 0,
        part: 0,
        target,
        source,
        change,
        from: None,
        grant_source,
        parts: 1,
    })
}
