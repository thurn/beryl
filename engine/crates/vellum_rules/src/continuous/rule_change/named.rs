//! Rule changes that read the card name the permanent making them chose as it entered: "Activated
//! abilities of sources with the chosen name can't be activated unless they're mana abilities."
//! and "Spells with the chosen name can't be cast."
//!
//! Implements: none. Reads rule changes after continuous effects have applied.

use vellum_kernel::query::Copiable;

use super::{maker_of, player_rules_of};
use crate::bitboard::Bitboard;
use crate::filter;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Rules, State};
use crate::table::GameTable;

/// Of `objects`, those whose activated abilities `player` may activate as far as `rules`, rule
/// changes that stop activating the abilities of sources with a chosen name, say. Find the
/// permanents that named a card once for all candidate sources. A rule change is numbered once for the game, so each permanent that makes it
/// can choose a different name.
///
/// A source's names come from its copiable values (see [CR 707.2]). For a split card
/// (see [CR 709.4a]), the object "has the chosen name if one of its names is the chosen name."
/// A face-down permanent
/// "becomes a 2/2 face-down creature with no text, no name, no subtypes, and no mana cost"
/// (see [CR 708.2a]). The choice of a card outside this game has no name to match here.
/// "Each opponent" and "you" are read for the maker's controller (see [CR 109.5]): "For a
/// static ability, this is the current controller of the object it's on."
///
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
/// [CR 708.2a]: https://yawgatog.com/resources/magic-rules/#R7082a
/// [CR 709.4a]: https://yawgatog.com/resources/magic-rules/#R7094a
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
pub(super) fn unnamed<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    rules: Rules,
    player: Seat,
    objects: Bitboard<L::Slot>,
) -> Bitboard<L::Slot> {
    if objects.is_empty() {
        return objects;
    }
    let mut allowed = objects;
    for name in prohibited_names(s, t, rules, player) {
        allowed = allowed.filter(|slot| !s.has_name(t, slot, name));
    }
    allowed
}

/// The card names that permanents making one of `rules` for `player` chose as they entered: a
/// rule change is numbered once for the game, so each permanent that makes it can choose a
/// different name. "Each opponent" and "you" are read for the maker's controller (see
/// [CR 109.5]): "For a static ability, this is the current controller of the object it's on."
/// The choice of a card outside this game has no name, and is not among them.
///
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
fn prohibited_names<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    rules: Rules,
    player: Seat,
) -> impl Iterator<Item = &'static str> + 'a {
    let lost = s.any_abilities_lost();
    s.chosen_names(t).filter_map(move |(maker, name)| {
        let made = player_rules_of(s, t, maker).common(rules);
        made.iter()
            .any(|id| {
                let p = &t.rule(id).players;
                (matches!(p, vellum_card::Players::EachPlayer)
                    || filter::is_for(p, player, s.derived(maker).controller))
                    && (!lost || maker_of(s, t, maker, id).is_some())
            })
            .then_some(name)
    })
}

/// Out of line: only a game with a card that stops casting by a chosen name comes here
/// (see [CR 601.3], see [CR 709.3a]).
///
/// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
/// [CR 709.3a]: https://yawgatog.com/resources/magic-rules/#R7093a
#[cold]
#[inline(never)]
pub(super) fn casts_a_prohibited_name<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    of_kind: Rules,
    player: Seat,
    spell: Copiable<L>,
) -> bool {
    let in_force = s.rules_for(player).common(of_kind);
    !in_force.is_empty()
        && prohibited_names(s, t, in_force, player).any(|name| spell.has_name(t, name))
}
