//! The rules the permanents' static abilities change for each player, found after every
//! layer has applied.
//!
//! Implements: CR 613.11

use vellum_kernel::derive::Rederive;

use crate::bitboard::Bitboard;
use crate::card::{AbilityIx, AbilityKind};
use crate::definition::Definition;
use crate::filter;
use crate::layout::{Layout, PerPlayer, Table};
use crate::replacement::event::{Listens, Replaces};
use crate::state::{AbilityMask, Derived, Flag, Rules, State};
use crate::table::{Capability, GameTable};

/// The kinds of events permanents listen to or replace, leaving out those that `rows`
/// says lost every ability.
pub(crate) fn listening<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    rows: &[Derived<L>],
) -> (Listens, Replaces) {
    scan_listening(
        s,
        t,
        |i| { rows[i].lost } == L::AbilityMask::ALL,
        |_, _, _, _| {},
    )
}

/// Folds the event masks while letting the caller read player rules from the same face.
#[allow(
    clippy::inline_always,
    reason = "removes the callbacks when the caller needs no rule or ability-loss checks"
)]
#[inline(always)]
fn scan_listening<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    lost_all: impl Fn(usize) -> bool,
    mut rules_of: impl FnMut(usize, Definition<L>, Replaces, bool),
) -> (Listens, Replaces) {
    let merges = t.can(Capability::Merges);
    let mut masks = (Listens::NONE, Replaces::NONE);
    for (i, &slot) in s.battlefield().iter().enumerate() {
        // A permanent that lost all its abilities contributes nothing (CR 613.1f).
        if lost_all(i) {
            continue;
        }
        let what = s.definition(slot);
        let replaces = what.may_replace(t);
        rules_of(i, what, replaces, merges);
        masks = (masks.0 | what.may_listen(t), masks.1 | replaces);
        if merges {
            masks = super::merged::masks(s, t, slot, masks);
        }
    }
    masks
}

/// The rules the permanents' static abilities change for each player, by seat, with those
/// the players' emblems change ([`super::emblems::player_rules`]) ([CR 613.11]): "Some
/// continuous effects affect game rules rather than objects. ... These effects are applied after
/// all other continuous effects have been applied." So control is settled: "each opponent" and
/// "you" in such an ability are read for the permanent's controller as layer 2 left it (see [CR 109.5]:
/// "For a static ability, this is the current controller of the object it's on."). A face-down
/// permanent has no abilities (see [CR 708.2]), which its copiable values answer for.
///
/// Reads these rules while collecting the battlefield's listening and replacement masks.
///
/// [CR 613.11]: https://yawgatog.com/resources/magic-rules/#R61311
/// [CR 109.5]: https://yawgatog.com/resources/magic-rules/#R1095
/// [CR 708.2]: https://yawgatog.com/resources/magic-rules/#R7082
#[inline(never)]
pub(super) fn listening_and_rules<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
) -> ((Listens, Replaces), PerPlayer<L, Rules>) {
    let mut rules = Table::filled(Rules::NONE);
    let masks = scan_listening(
        s,
        t,
        |i| { s.rows()[i].lost } == L::AbilityMask::ALL,
        |i, what, replaces, merges| {
            if replaces.changes_player_rules() {
                let made = what.player_rules(t);
                if !made.is_empty() {
                    player_rules_of(s, t, i, what, false, made, &mut rules);
                }
            }
            if merges && s.object(s.battlefield()[i]).flags().has(Flag::Copy) {
                merged_player_rules(s, t, i, &mut rules);
            }
        },
    );
    if t.can(Capability::EmblemStatics) {
        super::emblems::player_rules(s, t, &mut rules);
    }
    (masks, rules)
}

/// The rules in force from faces selected with the event masks before any layers applied.
/// This set is sufficient when no ability was removed. Only the settled controller and
/// the ability's condition can affect which players it applies to now (CR 613.11).
#[inline]
pub(super) fn of_makers<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    makers: Bitboard<L::Slot>,
) -> PerPlayer<L, Rules> {
    if makers.is_empty() && !t.can(Capability::EmblemStatics) {
        return Table::filled(Rules::NONE);
    }
    rules_of_makers(s, t, makers)
}

#[cold]
#[inline(never)]
fn rules_of_makers<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    makers: Bitboard<L::Slot>,
) -> PerPlayer<L, Rules> {
    let merges = t.can(Capability::Merges);
    // Player rules are joined by set union, so the order of the permanents is immaterial.
    let mut rules = makers.fold(Table::filled(Rules::NONE), |mut rules, slot| {
        let i = s
            .battlefield_position(slot)
            .expect("a battlefield rule maker");
        let what = s.definition(slot);
        let made = what.player_rules(t);
        if !made.is_empty() {
            player_rules_of(s, t, i, what, false, made, &mut rules);
        }
        if merges && s.object(slot).flags().has(Flag::Copy) {
            merged_player_rules(s, t, i, &mut rules);
        }
        rules
    });
    if t.can(Capability::EmblemStatics) {
        super::emblems::player_rules(s, t, &mut rules);
    }
    rules
}

/// Adds to `rules` those that the faces of the cards under the merged permanent at
/// battlefield position `i` change, if it is one: a merged permanent has every ability of
/// each card that represents it (see [CR 702.140e]). Out of line: only a copy in a game with a
/// card that merges comes here.
///
/// [CR 702.140e]: https://yawgatog.com/resources/magic-rules/#R702140e
#[inline(never)]
fn merged_player_rules<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    i: usize,
    rules: &mut PerPlayer<L, Rules>,
) {
    let slot = s.battlefield()[i];
    for (card, face) in s.copiable(slot).merged_faces(t) {
        let what = Definition::of_face(card, face);
        let made = what.player_rules(t);
        if !made.is_empty() {
            player_rules_of(s, t, i, what, true, made, rules);
        }
    }
}

/// Adds to `rules` the rules that `what`, the face of the permanent at battlefield position
/// `i` or, if `merged`, of a card under it, changes for each player, of those in `made`.
// Always inline: the scan above calls it for every permanent with such a rule, as the
// rollout benchmark's recomputes do, and left out of line it costs a call each.
#[allow(clippy::inline_always)]
#[inline(always)]
#[allow(
    clippy::disallowed_methods,
    reason = "the layers read a permanent's printed face up, by each ability's place on it"
)]
fn player_rules_of<L: Layout>(
    s: &Rederive<'_, L>,
    t: &GameTable,
    i: usize,
    what: Definition<L>,
    merged: bool,
    made: Rules,
    rules: &mut PerPlayer<L, Rules>,
) {
    let controller = s.rows()[i].controller;
    for (ability, n) in what.face(t).abilities.iter().zip(0..) {
        let (AbilityKind::Static, Some(rule)) = (ability.kind(), ability.rule()) else {
            continue;
        };
        // A permanent that lost the ability changes no rule (CR 613.1f).
        let has = if merged {
            super::merged::has_so_far(s, i)
                && crate::objects::designation::available(s, s.battlefield()[i], ability)
        } else {
            s.has_ability_so_far(i, AbilityIx::new(n))
        };
        if !has {
            continue;
        }
        // The card table has numbered every rule change its cards name.
        let Some(id) = t.rule_id(rule).filter(|&id| made.contains(id)) else {
            continue;
        };
        // See CR 611.3a: the effect "applies at any given moment to whatever its text indicates."
        if let Some(condition) = ability.condition()
            && !super::apply::holds_after_layers(s, t, i, condition)
        {
            continue;
        }
        // The rule is in force for those players from here: the ability did what it
        // says, as one that changes a permanent does as its layer applies.
        crate::coverage::hit(ability);
        // Each player's set is a union: the order they are met in is nothing.
        for player in s.players().in_seat_order() {
            if filter::is_for(&rule.players, player, controller) {
                rules[player.index()] = rules[player.index()].with(id);
            }
        }
    }
}
