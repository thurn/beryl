//! What the check asks of a face's casting options and the conditions on them.

use super::{Checked, Malformed, Moved, Scope};
use crate::{Ability, CastingOption, Face};

/// Whether each condition on one of `face`'s alternative costs, as Once Upon a Time's "If
/// this spell is the first spell you've cast this game", reads only what the card can refer
/// to. The condition is checked as part of the spell itself.
pub(super) const fn conditions(face: &Face, has_source: bool) -> Checked {
    let scope = Scope {
        face,
        ability: &Ability::spell(),
        for_a_player: false,
        for_an_object: false,
        has_source,
        moved: Moved::NONE,
    };
    let mut option = 0;
    while option < face.casting.len() {
        if let CastingOption::Alternative {
            condition: Some(condition),
            ..
        } = face.casting[option]
            && let Err(malformed) = scope.condition(condition)
        {
            return Err(malformed);
        }
        option += 1;
    }
    Ok(())
}

/// Whether a face's casting options are within the vocabulary's limits: at most two
/// [`CastingOption::Kicker`] entries (`Kicker [cost1] and/or [cost2]`), and none whose
/// mechanism is not built yet ([`Malformed::NotYet`]).
pub(super) const fn check_casting(face: &Face) -> Checked {
    let mut kickers = 0u8;
    let mut i = 0;
    while i < face.casting.len() {
        if let Some(entry) = not_yet_built(face.casting[i]) {
            return Err(Malformed::NotYet(entry));
        }
        if matches!(face.casting[i], CastingOption::Kicker { .. }) {
            kickers += 1;
            if kickers > 2 {
                return Err(Malformed::Paid);
            }
        }
        i += 1;
    }
    Ok(())
}

/// The name of `option` if it is declared for a mechanism that is not built yet. Each
/// mechanism's change removes its option from here.
const fn not_yet_built(option: CastingOption) -> Option<&'static str> {
    Some(match option {
        CastingOption::Madness(_) => "CastingOption::Madness",
        CastingOption::Foretell(_) => "CastingOption::Foretell",
        CastingOption::Blitz { .. } => "CastingOption::Blitz",
        CastingOption::Emerge { .. } => "CastingOption::Emerge",
        CastingOption::Bestow(_) => "CastingOption::Bestow",
        CastingOption::Disturb(_) => "CastingOption::Disturb",
        CastingOption::Retrace => "CastingOption::Retrace",
        CastingOption::Bargain => "CastingOption::Bargain",
        CastingOption::Casualty(_) => "CastingOption::Casualty",
        CastingOption::Buyback(_) => "CastingOption::Buyback",
        CastingOption::Entwine { .. } => "CastingOption::Entwine",
        CastingOption::Multikicker(_) => "CastingOption::Multikicker",
        CastingOption::Aftermath => "CastingOption::Aftermath",
        CastingOption::Kicker { .. }
        | CastingOption::Offspring(_)
        | CastingOption::Impending { .. }
        | CastingOption::Overload { .. }
        | CastingOption::Evoke { .. }
        | CastingOption::Alternative { .. }
        | CastingOption::Escape { .. }
        | CastingOption::Mutate { .. }
        | CastingOption::Morph(_)
        | CastingOption::Fuse
        | CastingOption::Prototype { .. }
        | CastingOption::Dash(_)
        | CastingOption::Warp(_)
        | CastingOption::Miracle(_)
        | CastingOption::Flashback { .. }
        | CastingOption::Replicate(_) => return None,
    })
}
