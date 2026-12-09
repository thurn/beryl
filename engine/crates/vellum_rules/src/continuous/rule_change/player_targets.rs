//! Rule changes that prevent players from being targeted.
//!
//! Implements: none. Filters targets under the rules declared by the parent module.

use vellum_card::{Colors, Governed, PlayerRules};

use crate::PlayerSet;

use super::{GameTable, Layout, RuleKind, Rules, Seat, State};

/// Whether a rule prevents the spell or ability from targeting `player`. Hexproof
/// ([CR 702.11c]) means "You can’t be the target of spells or abilities your opponents
/// control." Its color variants only apply to matching spells or ability sources
/// (see CR 702.11d). Protection from everything blocks every source (see CR 702.16j).
/// The same table mask gates these rules for games that use none of them.
///
/// [CR 702.11c]: https://yawgatog.com/resources/magic-rules/#R70211c
#[inline]
pub(crate) fn player_targeting_blocked<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    you: Seat,
    colors: impl FnOnce() -> Colors,
) -> bool {
    let of_kind = t.rules_of(RuleKind::Player);
    !of_kind.is_empty() && blocks(s, t, player, you, of_kind, colors)
}

/// Reads the table mask once for the whole set of candidates.
#[inline]
pub(crate) fn filter_player_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    players: PlayerSet,
    you: Seat,
    colors: impl Fn() -> Colors,
) -> PlayerSet {
    let of_kind = t.rules_of(RuleKind::Player);
    if of_kind.is_empty() {
        players
    } else {
        filter_blocked(s, t, players, you, of_kind, colors)
    }
}

#[cold]
#[inline(never)]
fn filter_blocked<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    players: PlayerSet,
    you: Seat,
    of_kind: Rules,
    colors: impl Fn() -> Colors,
) -> PlayerSet {
    players.filter(|player| !blocks(s, t, player, you, of_kind, &colors))
}

#[cold]
#[inline(never)]
fn blocks<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    you: Seat,
    of_kind: Rules,
    colors: impl FnOnce() -> Colors,
) -> bool {
    let rules = s.rules_for(player).common(of_kind);
    let changes = rules.iter().fold(PlayerRules::default(), |all, id| {
        let Governed::Player(changes) = t.rule(id).what else {
            unreachable!("a player rule");
        };
        all.union(changes)
    });
    changes.contains(PlayerRules::PROTECTION_FROM_EVERYTHING)
        || (s.opponents_of(player).contains(you)
            && (changes.contains(PlayerRules::HEXPROOF)
                || (!changes.hexproof_colors().is_empty()
                    && changes.hexproof_colors().intersects(colors()))))
}
