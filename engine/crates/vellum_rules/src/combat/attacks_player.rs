//! Requirements to attack some players ([`Governed::AttacksPlayerIfAble`]), as encore's copies
//! have: "attacks that opponent this turn if able". Each is one of a creature's requirements to
//! attack ([CR 508.1d]): "If the number of requirements that are being obeyed is fewer than the
//! maximum possible number of requirements that could be obeyed without disobeying any
//! restrictions, the declaration of attackers is illegal." It is obeyed only by attacking one
//! of the players it names, so attacking a planeswalker or a battle obeys none of it.
//!
//! Every function here is out of line and asked only in a game whose cards have a combat
//! requirement ([`crate::table::Capability::CombatRequirements`]).
//!
//! [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
//!
//! Implements: none. Counts the requirements of the declaration of attackers (CR 508.1).

use vellum_card::{Governed, Players};

use crate::PlayerSet;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleKind, Rules, State};
use crate::table::GameTable;

/// Of the requirements to attack in `rules`, a creature's, how many are to attack some players
/// ([`Governed::AttacksPlayerIfAble`]), which only attacking one of those players obeys.
#[cold]
#[inline(never)]
pub(crate) fn count(t: &GameTable, rules: Rules) -> u32 {
    let mut count = 0;
    for id in rules.common(t.rules_of(RuleKind::MustAttack)).iter() {
        if matches!(t.rule(id).what, Governed::AttacksPlayerIfAble(_)) {
            count += 1;
        }
    }
    count
}

/// How many of the requirements `rules` holds for the creature in `slot` attacking `player`
/// obeys: each requirement to attack some players that names `player`, read for the
/// creature's owner as "you" ([`Governed::AttacksPlayerIfAble`]).
#[cold]
#[inline(never)]
pub(crate) fn obeyed_by<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    rules: Rules,
    player: Seat,
) -> u32 {
    let Some(owner) = s.object(slot).owner() else {
        return 0;
    };
    let mut obeyed = 0;
    for id in rules.common(t.rules_of(RuleKind::MustAttack)).iter() {
        let rule = t.rule(id);
        if matches!(rule.what, Governed::AttacksPlayerIfAble(_))
            && named(s, rule.players, owner).contains(player)
        {
            obeyed += 1;
        }
    }
    obeyed
}

/// The players `players` names for `owner` as "you". The card table accepts only "each
/// opponent" (`vellum_kernel`'s `rule_changes::combat`).
fn named<L: Layout>(s: &State<L>, players: Players, owner: Seat) -> PlayerSet {
    if matches!(players, Players::EachOpponent) {
        s.opponents_of(owner)
    } else {
        PlayerSet::default()
    }
}
