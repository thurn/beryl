//! Rule changes that read the card name the permanent making them chose as it entered: "Activated
//! abilities of sources with the chosen name can't be activated unless they're mana abilities."
//! and "Spells with the chosen name can't be cast."
//!
//! Implements: none. Reads rule changes after continuous effects have applied.

use beryl_kernel::query::Copiable;

use super::{maker_of, player_rules_of};
use crate::bitboard::Bitboard;
use crate::filter;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleKind, Rules, State};
use crate::table::GameTable;

/// The rule changes in force that keep `player` from activating the activated abilities,
/// other than mana abilities, of some sources, as "Activated abilities of sources with the
/// chosen name can't be activated unless they're mana abilities." does (see [CR 602.5]): "A
/// player can't begin to activate an ability that's prohibited from being activated." A
/// prohibition beats a permission (see [CR 101.2]): "When a rule or effect allows or directs
/// something to happen, and another effect states that it can't happen, the "can't" effect
/// takes precedence." While none is in force, one AND and nothing else to ask; while one is,
/// [`unprohibited`] says which sources it stops.
///
/// [CR 602.5]: https://yawgatog.com/resources/magic-rules/#R6025
/// [CR 101.2]: https://yawgatog.com/resources/magic-rules/#R1012
#[inline]
pub(crate) fn prohibitions<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Rules {
    // The table's set first: in a game whose cards make no such change, the state is not read.
    let of_kind = t.rules_of(RuleKind::CantActivateNamed);
    if of_kind.is_empty() {
        return Rules::NONE;
    }
    s.rules_for(player).common(of_kind)
}

/// Of `objects`, those whose activated abilities `player` may activate as far as `rules`
/// ([`prohibitions`]) say. Find the permanents that named a card once for all candidate
/// sources. A rule change is numbered once for the game, so each permanent that makes it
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
#[cold]
#[inline(never)]
pub(crate) fn unprohibited<L: Layout>(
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
                (matches!(p, beryl_card::Players::EachPlayer)
                    || filter::is_for(p, player, s.derived(maker).controller))
                    && (!lost || maker_of(s, t, maker, id).is_some())
            })
            .then_some(name)
    })
}

/// Whether a rule change in force prohibits `player` from casting `spell`, the card with the
/// face it would be cast with up, for the card name a permanent chose as it entered, as
/// "Spells with the chosen name can't be cast." does (see [CR 601.3]): "A player can begin to
/// cast a spell only if a rule or effect allows that player to cast it and no rule or effect
/// prohibits that player from casting it." Only the half of a split card being cast is
/// evaluated (see [CR 709.3a]): "Only the chosen half is evaluated to see if it can be cast."
/// One AND while no card in the game makes such a change.
///
/// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
/// [CR 709.3a]: https://yawgatog.com/resources/magic-rules/#R7093a
#[inline]
pub(crate) fn cant_cast_named<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    spell: Copiable<L>,
) -> bool {
    let of_kind = t.rules_of(RuleKind::CantCastNamed);
    !of_kind.is_empty() && casts_a_prohibited_name(s, t, of_kind, player, spell)
}

/// Out of line: only a game with a card that stops casting by a chosen name comes here.
#[cold]
#[inline(never)]
fn casts_a_prohibited_name<L: Layout>(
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
