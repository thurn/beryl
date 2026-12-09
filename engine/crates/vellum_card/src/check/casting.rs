//! What the check asks of the conditions on a face's casting options.

use super::{Checked, Moved, Scope};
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
