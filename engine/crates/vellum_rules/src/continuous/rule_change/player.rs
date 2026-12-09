//! Rule changes on the players themselves ([`PlayerRules`]): "Your life total can't change",
//! "Players can't gain life", "You have no maximum hand size", "You gain protection from
//! everything", "Each opponent can't draw more than one card each turn".
//!
//! Implements: none. Reads rule changes after continuous effects have applied.

use vellum_card::{Governed, PlayerRules};

use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{Count, RuleKind, Rules, State};
use crate::table::GameTable;

/// Whether `player`'s life total can change: no rule change in force says it can't, as "Until
/// your next turn, your life total can't change" does (see [CR 119.7], see [CR 119.8]). One AND while
/// no card in the game makes a change to players. Every loss of life and every payment of life
/// asks here, and every gain asks [`life_can_rise`].
///
/// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
/// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
#[inline]
pub(crate) fn life_can_change<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    !player_rule(s, t, player, PlayerRules::LIFE_CANT_CHANGE)
}

/// Whether `player`'s life total can go up: no rule change in force says their life total
/// can't change or that they can't gain life (see [CR 119.7]): "If an effect says that a player
/// can't gain life, that player can't make an exchange such that the player's life total would
/// become higher ... a replacement effect that would replace a life gain event affecting that
/// player won't do anything." One test of both changes, and one AND while no card in the game
/// makes a change to players. Every gain of life asks here before any replacement applies.
///
/// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
#[inline]
pub(crate) fn life_can_rise<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    !player_rule_any(
        s,
        t,
        player,
        PlayerRules::LIFE_CANT_CHANGE.union(PlayerRules::CANT_GAIN_LIFE),
    )
}

/// Whether `player` has protection from everything (see [CR 702.16j]): "Such a permanent or player
/// can't be targeted by spells or abilities and can't be enchanted by Auras. ... All damage
/// that would be dealt to such a permanent or player is prevented." One AND while no card in
/// the game makes a change to players.
///
/// [CR 702.16j]: https://yawgatog.com/resources/magic-rules/#R70216j
#[inline]
pub fn protected_from_everything<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    player_rule(s, t, player, PlayerRules::PROTECTION_FROM_EVERYTHING)
}

/// The player's hand limit for cleanup (see [CR 514.1]): "if the active player's hand
/// contains more cards than their maximum hand size (normally seven), they discard
/// enough cards to reduce their hand size to that number."
///
/// [CR 514.1]: https://yawgatog.com/resources/magic-rules/#R5141
#[inline]
pub fn maximum_hand<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> u32 {
    if player_rule(s, t, player, PlayerRules::NO_MAXIMUM_HAND_SIZE) {
        u32::MAX
    } else {
        t.format().maximum_hand()
    }
}

/// How many of `cards` draws `player` may make now. A rule change in force for them that says
/// they "can't draw more than one card each turn" ([`PlayerRules::ONE_DRAW_EACH_TURN`]) leaves
/// them one draw while they have drawn no card this turn and none once they have, and the other
/// draws can't happen. Only a card actually drawn is counted, including one drawn before the
/// change began (see [CR 614.17a]): "'Can't' effects must exist before the appropriate event
/// occurs—they can't 'go back in time' and change something that's already happened." One AND
/// while no card in the game makes a change to players.
///
/// [CR 614.17a]: https://yawgatog.com/resources/magic-rules/#R61417a
#[inline]
pub(crate) fn draws_allowed<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cards: L::Count,
) -> L::Count {
    if limits_draws(s, t, player) {
        one_draw_left(s, player, cards)
    } else {
        cards
    }
}

/// Whether a rule change in force for `player` says they can't draw more than one card each
/// turn ([`draws_allowed`]). One AND while no card in the game makes a change to players.
#[inline]
pub(crate) fn limits_draws<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    player_rule(s, t, player, PlayerRules::ONE_DRAW_EACH_TURN)
}

/// [`draws_allowed`] for a player who can't draw more than one card each turn. Out of line:
/// only a game with that change in force comes here.
#[cold]
#[inline(never)]
fn one_draw_left<L: Layout>(s: &State<L>, player: Seat, cards: L::Count) -> L::Count {
    use vellum_kernel::Number as _;
    if s.counted(Count::CardsDrawn, player).to_i64() >= 1 {
        L::Count::ZERO
    } else {
        cards.min(L::Count::ONE)
    }
}

/// Whether a rule change in force for `player` makes the change `which` to them. The card
/// table's set of changes to players is read first, so a game whose cards make none reads
/// nothing of the state.
#[inline]
fn player_rule<L: Layout>(s: &State<L>, t: &GameTable, player: Seat, which: PlayerRules) -> bool {
    let of_kind = t.rules_of(RuleKind::Player);
    !of_kind.is_empty() && makes(t, s.rules_for(player).common(of_kind), which)
}

/// Whether a rule change in force for `player` makes any of the changes in `mask` to them, in
/// one pass over their changes: [`player_rule`] for several changes that a rule treats alike.
#[inline]
fn player_rule_any<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    mask: PlayerRules,
) -> bool {
    let of_kind = t.rules_of(RuleKind::Player);
    !of_kind.is_empty() && makes_any(t, s.rules_for(player).common(of_kind), mask)
}

/// Whether one of `rules`, which change players, makes the change `which`. Out of line: only a
/// game with such a change in force comes here.
#[inline(never)]
fn makes(t: &GameTable, rules: Rules, which: PlayerRules) -> bool {
    rules
        .iter()
        .any(|id| matches!(t.rule(id).what, Governed::Player(changes) if changes.contains(which)))
}

/// Whether one of `rules`, which change players, makes any change in `mask`. Out of line, as
/// [`makes`] is.
#[inline(never)]
fn makes_any(t: &GameTable, rules: Rules, mask: PlayerRules) -> bool {
    rules
        .iter()
        .any(|id| matches!(t.rule(id).what, Governed::Player(changes) if changes.intersects(mask)))
}
