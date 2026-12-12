//! Combat against more than one defending player: what each attacker may attack, and the
//! declaration of blockers by each defending player in turn.
//!
//! A game of two has one defending player. There every function here answers as the
//! declaration did before games seated more than two: the one attack option for the player is
//! [`Opt::Defender`]`(None)`, and the one defending player declares blockers with
//! `done` empty in [`Pending::DeclareBlockers`], so its decisions and state hashes are
//! unchanged.
//!
//! Implements: CR 802.3, CR 802.4

use crate::PlayerSet;
use crate::decision::{OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::state::{AttackTarget, Pending, State};
use crate::table::GameTable;

/// The attack option for each defending player of a game with more than one, in turn order
/// from the active player, pushed onto `list` ([CR 802.3]): "As the attacking player declares
/// each attacking creature, they choose a defending player, a planeswalker controlled by a
/// defending player, or a battle protected by a defending player for it to attack."
///
/// [CR 802.3]: https://yawgatog.com/resources/magic-rules/#R8023
#[cold]
#[inline(never)]
pub(super) fn push_players<L: Layout>(
    s: &State<L>,
    defending: PlayerSet,
    list: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    for player in s.players_in_turn_order(defending) {
        list.push(Opt::AttackPlayer(player))?;
    }
    Ok(())
}

/// The defending players who have declared blockers or been passed over this combat: those
/// the open block declaration names, or nobody before it opens.
#[inline]
pub(super) fn done<L: Layout>(s: &State<L>) -> PlayerSet {
    if let Pending::DeclareBlockers { done, .. } = *s.pending() {
        done
    } else {
        PlayerSet::NOBODY
    }
}

/// The defending player declaring blockers now: the first in turn order from the active
/// player of those not yet done ([CR 802.4]): "each defending player in APNAP order declares
/// blockers as the declare blockers step begins. ... The first defending player declares all
/// their blocks, then the second defending player, and so on." In a game of two, the one
/// defending player.
///
/// [CR 802.4]: https://yawgatog.com/resources/magic-rules/#R8024
#[inline]
pub fn blocking_player<L: Layout>(s: &State<L>) -> Option<Seat> {
    let done = done(s);
    s.players_in_turn_order(s.defending_players())
        .find(|&player| !done.contains(player))
}

/// The first defending player not in `done`, in turn order, who has a creature that can block
/// now, with `done` grown by the players passed over for having none. A player who is not
/// being attacked has nothing to block, so only those attacked declare ([CR 802.4]): "If more
/// than one player is being attacked, controls a planeswalker that's being attacked, or
/// protects a battle that's being attacked, each defending player in APNAP order declares
/// blockers".
///
/// [CR 802.4]: https://yawgatog.com/resources/magic-rules/#R8024
#[inline]
pub(super) fn next_blocking_player<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    mut done: PlayerSet,
) -> Option<(Seat, PlayerSet)> {
    while let Some(player) = s
        .players_in_turn_order(s.defending_players())
        .find(|&player| !done.contains(player))
    {
        if super::can_declare_blockers_as(s, t, player) {
            return Some((player, done));
        }
        done.insert(player);
    }
    None
}

/// Once the defending player declaring blockers is done, opens the declaration of the next
/// defending player who can block, if any. Whether it opened one.
#[cold]
#[inline(never)]
pub(super) fn ask_next<L: Layout>(s: &mut State<L>, t: &GameTable, mut done: PlayerSet) -> bool {
    let Some(finished) = s
        .players_in_turn_order(s.defending_players())
        .find(|&player| !done.contains(player))
    else {
        return false;
    };
    done.insert(finished);
    let Some((_, done)) = next_blocking_player(s, t, done) else {
        return false;
    };
    s.ask(Pending::DeclareBlockers {
        blocker: None,
        done,
    });
    true
}

/// Whether the creature attacking `target` is attacking `player` or a planeswalker they
/// control, the only attackers `player`'s creatures can block ([CR 802.4a]): "A defending
/// player can block only with creatures they control. Those creatures can block only creatures
/// attacking that player, a planeswalker that player controls, or a battle that player
/// protects." A layout of two seats has one defending player, who is always the one attacked,
/// so it never asks.
///
/// [CR 802.4a]: https://yawgatog.com/resources/magic-rules/#R8024a
#[cold]
#[inline(never)]
pub(super) fn attacks<L: Layout>(s: &State<L>, target: AttackTarget<L>, player: Seat) -> bool {
    match target {
        AttackTarget::Player(attacked) => attacked == player,
        AttackTarget::Planeswalker(walker) => s.controller(walker) == player,
        AttackTarget::Battle(battle) => s.protector(battle) == Some(player),
        AttackTarget::Removed => false,
    }
}

/// Whether the attacker in `slot` counts when `player`'s blocks are checked ([CR 802.4b]):
/// "When determining whether a defending player's blocks are legal, ignore any creatures
/// attacking other players and any blocking creatures controlled by other players."
///
/// [CR 802.4b]: https://yawgatog.com/resources/magic-rules/#R8024b
#[inline]
pub(super) fn counts_against<L: Layout>(s: &State<L>, slot: L::Slot, player: Seat) -> bool {
    s.defending_players().count() == 1 || s.defending_player(slot) == Some(player)
}
