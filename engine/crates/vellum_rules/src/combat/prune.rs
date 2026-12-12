//! Removing permanents from combat while combat goes on, after the layers settle.
//!
//! Implements: none. It applies CR 506.4, which the parent module declares.

use crate::card::Types;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{AttackTarget, CombatRole, State};

/// Removes from combat what CR 506.4 removes while combat goes on: "A permanent is removed
/// from combat if it leaves the battlefield, if its controller ... changes, ... if it's a
/// planeswalker that's being attacked and stops being a planeswalker, ... or if it's an
/// attacking or blocking creature that ... stops being a creature". Leaving the battlefield
/// is handled as objects change zones; this handles the rest, after the layers settle.
///
/// [CR 506.4](https://yawgatog.com/resources/magic-rules/#R5064): "A creature that's removed from
/// combat stops being an attacking, blocking, blocked, and/or unblocked creature. A planeswalker or
/// battle that's removed from combat stops being attacked."
pub(crate) fn prune<L: Layout>(s: &mut State<L>) {
    // A permanent keeps no record of who controlled it as it was declared. An attacker's
    // controller was the attacking player. A blocker's, and an attacked planeswalker's, was a
    // defending player, of which a two-player game has one: with more, a change from one
    // defending player to another is a change this does not see.
    let attacking = s.turn().active();
    let defending = s.defending_players();
    let mut index = 0;
    while let Some(&slot) = s.battlefield().get(index) {
        index += 1;
        let (attacker, target) = match s.object(slot).combat() {
            CombatRole::None => continue,
            CombatRole::Attacking { target, .. } => (true, Some(*target)),
            CombatRole::Blocking { .. } => (false, None),
        };
        let changed = |controller: Seat| {
            if attacker {
                controller != attacking
            } else {
                !defending.contains(controller)
            }
        };
        // CR 506.4 also removes "an attacking or blocking creature that ... becomes a
        // battle".
        let types = s.derived(slot).types;
        if !types.contains(Types::CREATURE)
            || types.contains(Types::BATTLE)
            || changed(s.controller(slot))
        {
            let permanent = s.permanent_at(slot).expect("a permanent in combat");
            s.remove_from_combat(permanent);
        } else if let Some(target) = target
            && match target {
                AttackTarget::Planeswalker(walker) => {
                    !defending.contains(s.controller(walker))
                        || !s.derived(walker).types.contains(Types::PLANESWALKER)
                }
                AttackTarget::Battle(battle) => super::battles::left_combat(s, battle),
                AttackTarget::Player(_) | AttackTarget::Removed => false,
            }
        {
            let attacker = s.permanent_at(slot).expect("an attacking permanent");
            s.choose_attacked(attacker, AttackTarget::Removed);
        }
    }
}
