//! How many lands a player may play this turn: the format's number and the extra land plays
//! the rule changes in force for them add (see [CR 305.2]): "A player can normally play one
//! land during their turn; however, continuous effects may increase this number." A game whose
//! cards make no such change asks one test of its table.
//!
//! [CR 305.2]: https://yawgatog.com/resources/magic-rules/#R3052
//!
//! Implements: none. Counts the land plays the turn module compares (see CR 305.2a).

use vellum_card::Governed;

use super::rule_change::{maker_of, object_rules, own_condition_holds};
use crate::filter;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleKind, Rules, State};
use crate::table::GameTable;

/// The number of lands `player` can play this turn (see [CR 305.2a]): "compare the number of
/// lands the player can play this turn with the number of lands they have already played this
/// turn". The format's number, one in every format so far, and the extra plays of each
/// permanent whose static ability makes a [`Governed::ExtraLandPlays`] for `player`. After one
/// test, the format's number in a game whose cards make no such change.
///
/// [CR 305.2a]: https://yawgatog.com/resources/magic-rules/#R3052a
#[inline]
pub(crate) fn land_plays<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> u32 {
    let normal = u32::from(t.format().lands_each_turn());
    let of_kind = t.rules_of(RuleKind::ExtraLandPlays);
    if of_kind.is_empty() {
        return normal;
    }
    normal + extra_land_plays(s, t, player, of_kind)
}

/// How many more lands `player` may play this turn ([`land_plays`]), none once they have played
/// as many as they can.
pub fn land_plays_left<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> u32 {
    land_plays(s, t, player).saturating_sub(u32::from(s.player(player).lands_played()))
}

/// The extra land plays of [`land_plays`] in a game whose cards make some, of `of_kind`: the
/// sum over the permanents that make one in force for `player`, each counted once for each such
/// rule it makes. A rule change is numbered once for the game, so two permanents with the same
/// ability are counted as two, as two Explorations let a player play three lands. The sum is
/// not bounded by a byte: there are at most as many rules as [`Rules::CAPACITY`], each adding
/// at most 255, on each permanent.
#[cold]
#[inline(never)]
fn extra_land_plays<L: Layout>(s: &State<L>, t: &GameTable, player: Seat, of_kind: Rules) -> u32 {
    let in_force = s.rules_for(player).common(of_kind);
    if in_force.is_empty() {
        return 0;
    }
    let lost = s.any_abilities_lost();
    let mut total = 0;
    for (maker, d) in s.permanents_with_derived() {
        for id in object_rules(s, t, maker).common(in_force).iter() {
            let rule = t.rule(id);
            let Governed::ExtraLandPlays(n) = rule.what else {
                unreachable!("a rule change of the kind that adds land plays");
            };
            if filter::is_for(&rule.players, player, d.controller)
                && (!lost || maker_of(s, t, maker, id).is_some())
                && own_condition_holds(s, t, maker, id)
            {
                total += u32::from(n);
            }
        }
    }
    total
}
