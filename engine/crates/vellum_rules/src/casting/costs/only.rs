//! The casting options a triggered ability offers when it lets its card be cast only for one
//! alternative cost: miracle's and madness's.
//!
//! Implements: none. Lists the options a cast for one alternative cost offers.

use crate::card::{CastingOption, Castings, Face, OptionKind};

/// The sets of a face's casting options that a triggered ability offering only the
/// alternative cost `only` lets its card be cast with. Miracle's (see [CR 702.94a]): "you may
/// cast it by paying [cost] rather than its mana cost." Madness's (see [CR 702.35a]): "its
/// owner may cast it by paying [cost] rather than paying its mana cost." That cost is an
/// alternative cost, so no other alternative cost joins it (see CR 118.9a), and the optional
/// additional costs may.
///
/// [CR 702.94a]: https://yawgatog.com/resources/magic-rules/#R70294a
/// [CR 702.35a]: https://yawgatog.com/resources/magic-rules/#R70235a
pub(in crate::casting) fn only_sets(
    face: &Face,
    only: OptionKind,
) -> impl Iterator<Item = Castings> + '_ {
    Castings::subsets(face).filter(move |&costs| {
        let mut found = false;
        for option in costs.paid(face) {
            if !found && option.option_kind() == only {
                found = true;
                continue;
            }
            match option {
                CastingOption::Kicker { .. }
                | CastingOption::Offspring(_)
                | CastingOption::Bargain
                | CastingOption::Gift
                | CastingOption::Casualty(_)
                | CastingOption::Entwine { .. }
                | CastingOption::Buyback(_) => {}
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
                | CastingOption::Megamorph(_)
                | CastingOption::Disguise(_)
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
                | CastingOption::Multikicker(_)
                | CastingOption::Aftermath => return false,
            }
        }
        found && !face.is_prototyped() && !face.is_bestowed()
    })
}
