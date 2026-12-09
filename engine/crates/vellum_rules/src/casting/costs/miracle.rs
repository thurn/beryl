//! The casting options miracle's triggered ability offers.
//!
//! Implements: none. Lists the casting options miracle's triggered ability offers.

use crate::card::{CastingOption, Castings, Face};

/// The sets of a face's casting options that miracle's triggered ability lets its card be
/// cast with (see [CR 702.94a]): "you may cast it by paying [cost] rather than its mana
/// cost." The miracle cost is an alternative cost, so no other alternative cost joins it (see
/// CR 118.9a), and the additional costs may.
///
/// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
pub(in crate::casting) fn miracle_sets(face: &Face) -> impl Iterator<Item = Castings> + '_ {
    Castings::subsets(face).filter(move |&costs| {
        let mut miracle = false;
        for option in costs.paid(face) {
            match option {
                CastingOption::Miracle(_) if !miracle => miracle = true,
                CastingOption::Kicker { .. } | CastingOption::Offspring(_) => {}
                CastingOption::Miracle(_)
                | CastingOption::Impending { .. }
                | CastingOption::Overload { .. }
                | CastingOption::Evoke { .. }
                | CastingOption::Dash(_)
                | CastingOption::Warp(_)
                | CastingOption::Alternative { .. }
                | CastingOption::Escape { .. }
                | CastingOption::Flashback { .. }
                | CastingOption::Mutate { .. }
                | CastingOption::Morph(_)
                | CastingOption::Fuse
                | CastingOption::Prototype { .. }
                | CastingOption::Replicate(_)
                | CastingOption::Madness(_)
                | CastingOption::Foretell(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. }
                | CastingOption::Bestow(_)
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Bargain
                | CastingOption::Casualty(_)
                | CastingOption::Buyback(_)
                | CastingOption::Entwine { .. }
                | CastingOption::Multikicker(_)
                | CastingOption::Aftermath => return false,
            }
        }
        miracle && !face.is_prototyped()
    })
}
