//! The least value X may take when a spell is cast.
//!
//! Implements: none. Reads the casting options its parent module's rules choose (see CR 107.3).

use crate::card::{CastingOption, Castings, Face};

/// Whether X is announced for this cast, and the least value it may take.
///
/// [CR 107.3b](https://yawgatog.com/resources/magic-rules/#R1073b): an effect that lets a
/// player cast a spell "while paying neither its mana cost nor an alternative cost that
/// includes X, then the only legal choice for X is 0."
pub(in crate::casting) fn x_range_start(face: &Face, costs: Castings, free: bool) -> Option<u8> {
    if costs.is_empty() {
        return (face.cost.x > 0 && !free).then_some(0);
    }
    let alternative = costs.paid(face).any(CastingOption::is_alternative);
    let in_mana_cost = face.cost.x > 0 && !free && !alternative;
    let mut min = None;
    for o in costs.paid(face) {
        if o.cost().x > 0 {
            let least = match o {
                CastingOption::Kicker { min_x, .. } => min_x,
                CastingOption::Offspring(_)
                | CastingOption::Replicate(_)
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
                | CastingOption::Miracle(_)
                | CastingOption::Madness(_)
                | CastingOption::Foretell(_)
                | CastingOption::Blitz { .. }
                | CastingOption::Emerge { .. }
                | CastingOption::Bestow(_)
                | CastingOption::Disturb(_)
                | CastingOption::Retrace
                | CastingOption::Bargain
                | CastingOption::Gift
                | CastingOption::Casualty(_)
                | CastingOption::Buyback(_)
                | CastingOption::Entwine { .. }
                | CastingOption::Multikicker(_)
                | CastingOption::Aftermath => 0,
            };
            min = Some(min.map_or(least, |m: u8| m.max(least)));
        }
    }
    if in_mana_cost {
        min = Some(min.unwrap_or(0));
    }
    min
}
