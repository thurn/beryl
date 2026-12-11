//! Whether the order of the timestamps of permanents that entered the battlefield together
//! could change the layer results, so that their controller is asked for it
//! (see [CR 613.7m]): "Objects controlled by the active player ... have an earlier relative
//! timestamp in the order of that player's choice". A choice that cannot change anything is
//! not asked.
//!
//! The test is the one the layers use to find effects that may depend on each other
//! ([`super::dependency`]): two effects in one layer may interact when one reads what the
//! other writes. Here two effects that write the same characteristic count too, unless they
//! give the same result in either order ([`LayerChange::commutes_with`]), because timestamp
//! order alone decides which of them applies last.
//!
//! Implements: none. Determines whether relative timestamps can change layer results.
//!
//! [CR 613.7m]: https://yawgatog.com/resources/magic-rules/#R6137m

use super::{apply, granted};
use crate::card::{AbilityIx, Layer};
use crate::layout::Layout;
use crate::state::{Characteristics, LayerChange, State};
use crate::table::GameTable;

/// One part of the effect of a static ability, as far as its order among others goes.
#[derive(Clone, Copy)]
struct Part {
    layer: Layer,
    /// What finding its existence, its set and its amount reads of the layer results.
    reads: Characteristics,
    change: LayerChange,
}

impl Part {
    /// Whether applying `self` and `other` in the other order could change the results.
    fn interacts(self, other: Part) -> bool {
        let (a, b) = (self.change.writes(), other.change.writes());
        self.layer == other.layer
            && (self.reads.intersects(b)
                || other.reads.intersects(a)
                || (a.intersects(b) && !commutes(self.change, other.change)))
    }
}

/// Whether two changes commute. A change whose amount the layers read names its ability by
/// index alone, so two from different cards may look equal: those never commute.
fn commutes(a: LayerChange, b: LayerChange) -> bool {
    !matches!(a, LayerChange::Read { .. }) && a.commutes_with(b)
}

/// Whether the order of `slots`' timestamps, permanents on the battlefield controlled by
/// one player that entered it together, could change the layer results: whether two of
/// them have static abilities with parts in one layer that interact ([`Part::interacts`]).
/// Two permanents with the same copiable values never count: swapping their timestamps
/// changes nothing.
pub(crate) fn order_may_matter<L: Layout>(s: &State<L>, t: &GameTable, slots: &[L::Slot]) -> bool {
    slots.iter().enumerate().any(|(i, &a)| {
        slots[i + 1..].iter().any(|&b| {
            s.definition(a).record(t) != s.definition(b).record(t)
                && parts(s, t, a).any(|x| parts(s, t, b).any(|y| x.interacts(y)))
        })
    })
}

/// The parts of the effects of the static abilities of the permanent in `slot` that apply
/// in layers ([CR 613.6]): "If an effect should be applied in different layers and/or
/// sublayers, the parts of the effect each apply in their appropriate ones." What each reads
/// is what [`super::dependency`] finds for its first part, for every part: more than it
/// may read, never less.
///
/// [CR 613.6]: https://yawgatog.com/resources/magic-rules/#R6136
#[allow(
    clippy::disallowed_methods,
    reason = "the layers read a permanent's printed face up, by each ability's place on it"
)]
fn parts<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    slot: L::Slot,
) -> impl Iterator<Item = Part> + 'a {
    let what = s.definition(slot);
    let face = what.face(t);
    let (_, face_ix) = what.record(t);
    let you = s.controller(slot);
    let words = s.words_of(slot);
    face.abilities
        .iter()
        .zip(0..)
        .filter_map(|(ability, n)| ability.layer().map(|spec| (n, spec)))
        .flat_map(move |(n, spec)| {
            let reads = apply::existence_reads(spec);
            spec.modifications
                .iter()
                .zip(0..)
                .map(move |(&modification, part)| {
                    // As the layers list it, "the chosen color" read from the permanent, so
                    // that only a part with an amount, or one that lends abilities, is left
                    // to read as it applies.
                    let chosen = || s.chosen_color(slot);
                    let change = LayerChange::resolve(modification, you, &words, chosen)
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| {
                            let ability = AbilityIx::new(n);
                            granted::unresolved_static_change(modification, face_ix, ability, part)
                        });
                    let amount = apply::amount_reads(spec, change);
                    Part {
                        layer: change.layer(),
                        reads: reads.union(amount),
                        change,
                    }
                })
        })
}
