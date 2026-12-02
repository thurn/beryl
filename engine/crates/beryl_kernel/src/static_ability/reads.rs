//! What a condition's amounts read: counters, and whether permanents can share an answer.
//!
//! Implements: none. Reads static ability and state trigger conditions.

use beryl_card::{Condition, CounterKind, Players};

use super::{Counted, compares, watched};

/// Whether every permanent with the same card, ability and controller gets the same answer to
/// this state trigger's `condition`: it is [`watched`] and compares no counters, so it reads
/// only permanents through a filter, a life total or a hand size, all for the controller.
pub fn shared(condition: &Condition) -> bool {
    watched(condition) && !compares(condition, &|n| matches!(n, Counted::Counters(_)))
}

/// Whether a static ability's "as long as" reads the number of `kind` counters on the
/// permanent with the ability, so that a change in it may change whether the ability
/// applies.
pub fn reads_counters(condition: &Condition, kind: CounterKind) -> bool {
    compares(
        condition,
        &|n| matches!(n, Counted::Counters(k) if *k == kind),
    )
}

/// The players of a "during your turn" or "during an opponent's turn" that a static ability's
/// condition can say ([`Condition::TurnOf`]): you, or each opponent, of the permanent's
/// controller. `None` for any other player, which the card table refuses.
pub(super) const fn turn_of(players: Players) -> Option<Players> {
    match players {
        Players::You | Players::EachOpponent => Some(players),
        Players::EachPlayer
        | Players::Target(_)
        | Players::ControllerOf(_)
        | Players::OwnerOf(_)
        | Players::Enchanted
        | Players::ThatPlayer
        | Players::DefendingPlayer
        | Players::SubgameNonwinners
        | Players::EachOther(_) => None,
    }
}

/// Whether `condition` asks whose turn it is ([`Condition::TurnOf`]), which only the
/// beginning of a turn changes ([`super::Inputs::TURN`]).
pub(super) fn asks_turn(condition: &Condition) -> bool {
    condition.any(&|c| matches!(c, Condition::TurnOf(_)))
}
