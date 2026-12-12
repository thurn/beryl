//! Putting a permanent onto the battlefield attacking what the creature returned to pay its
//! ability's cost was attacking, as ninjutsu does, and leaving a noncreature permanent that
//! enters this way out of combat. Tokens created attacking are `tokens`' (see CR 508.4).
//!
//! Implements: CR 506.3a, CR 702.49

use vellum_card::Attacking;

use crate::bitboard::Bitboard;
use crate::card::Types;
use crate::combat;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::state::{AttackTarget, ObjectRef, State};

/// What a permanent that `controller` puts onto the battlefield with the ability of `source`
/// attacks, as `how` says, or `None` if it enters out of combat.
///
/// Ninjutsu ([CR 702.49a]): "“Ninjutsu [cost]” means “[Cost], Reveal this card from your hand,
/// Return an unblocked attacking creature you control to its owner's hand: Put this card onto
/// the battlefield from your hand tapped and attacking.”" It attacks what the returned
/// creature attacked ([CR 702.49c]): "The creature put onto the battlefield with the ninjutsu
/// ability enters attacking the same player, planeswalker, or battle as the creature that was
/// returned to its owner's hand." Paying the cost had the source remember that
/// ([`State::cost_attacked`]).
///
/// It attacks only as the attacking player's, during combat (see [CR 506.3b]): "If an effect
/// would put a creature onto the battlefield attacking under the control of any player except
/// an attacking player, that creature does enter the battlefield, but it's never considered
/// to be an attacking creature." Nor does it attack a planeswalker that has left the
/// battlefield, stopped being a planeswalker or changed sides since (see [CR 508.4a]): "The
/// same is true if a creature would be put onto the battlefield attacking a planeswalker or
/// battle and that permanent is no longer on the battlefield, is no longer a planeswalker or
/// battle, is a planeswalker that is no longer controlled by a defending player".
///
/// [CR 702.49a]: https://yawgatog.com/resources/magic-rules/#R70249a
/// [CR 702.49c]: https://yawgatog.com/resources/magic-rules/#R70249c
/// [CR 506.3b]: https://yawgatog.com/resources/magic-rules/#R5063b
/// [CR 508.4a]: https://yawgatog.com/resources/magic-rules/#R5084a
#[cold]
#[inline(never)]
pub(super) fn target<L: Layout>(
    s: &State<L>,
    how: Attacking,
    source: ObjectRef<L>,
    controller: Seat,
) -> Option<AttackTarget<L>> {
    match how {
        Attacking::WhatCostAttacked => {}
    }
    if !combat::in_combat(s.turn().step()) || s.turn().active() != controller {
        return None;
    }
    // The source is the card in its owner's hand that the ability puts onto the battlefield.
    // Once it has left, it is a new object that remembers nothing (see CR 400.7).
    if s.object_ref(source.slot) != source {
        return None;
    }
    let defending = s.defending_players();
    match s.cost_attacked(source.slot)? {
        AttackTarget::Player(player) => defending
            .contains(player)
            .then_some(AttackTarget::Player(player)),
        AttackTarget::Planeswalker(walker) => {
            (s.derived(walker).types.contains(Types::PLANESWALKER)
                && defending.contains(s.controller(walker)))
            .then_some(AttackTarget::Planeswalker(walker))
        }
        AttackTarget::Battle(battle) => (s.derived(battle).types.contains(Types::BATTLE)
            && s.protector(battle).is_some_and(|p| defending.contains(p)))
        .then_some(AttackTarget::Battle(battle)),
        AttackTarget::Removed => None,
    }
}

/// Removes from combat each of `entered`, put onto the battlefield attacking, that is not a
/// creature ([CR 506.3a]): "If an effect would put a noncreature permanent onto the
/// battlefield attacking or blocking, the permanent does enter the battlefield but it's never
/// considered to be an attacking or blocking permanent." Read once it is on the battlefield,
/// where an effect may make it a creature, as one makes Kaito a creature during his
/// controller's turn.
///
/// [CR 506.3a]: https://yawgatog.com/resources/magic-rules/#R5063a
#[cold]
#[inline(never)]
pub(super) fn leave_noncreatures<L: Layout>(
    game: &mut Game<'_, L>,
    entered: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let (s, t) = (&mut *game.state, game.table);
    let noncreatures = entered.filter(|slot| {
        s.object(slot).is_attacking() && !s.derived(slot).types.contains(Types::CREATURE)
    });
    if noncreatures.is_empty() {
        return Ok(());
    }
    for &slot in s.in_game_order(t, noncreatures)?.iter() {
        if let Some(permanent) = s.permanent_at(slot) {
            s.remove_from_combat(permanent);
        }
    }
    Ok(())
}
