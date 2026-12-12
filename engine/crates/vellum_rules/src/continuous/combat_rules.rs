//! Combat requirements, restrictions and costs to attack in force (see [CR 508.1c], see
//! [CR 508.1d], see [CR 509.1b], see [CR 509.1c]): the rule changes the declarations of
//! attackers and blockers obey, found on the creature they are about or for the player they
//! apply to. A game whose cards have none asks one test of its table.
//!
//! [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
//! [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
//! [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
//! [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
//!
//! Implements: none. Reads combat rule changes for the declarations that obey them.

use vellum_card::{Governed, ManaCost};

use super::rule_change::{maker_of, object_rules, own_condition_holds};
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{RuleId, RuleKind, Rules, State};
use crate::table::{Capability, GameTable};

/// The combat requirements and restrictions in force about the creature in `slot`
/// ([`RuleKind::OF_A_CREATURE_IN_COMBAT`]), which the declarations of attackers and blockers
/// obey (see [CR 508.1c], see [CR 508.1d], see [CR 509.1b], see [CR 509.1c]): "The defending
/// player checks each creature they control to see whether it's affected by any requirements
/// (effects that say a creature must block, or that it must block if some condition is
/// met)." One test in a game whose cards have none ([`Capability::CombatRequirements`]).
///
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
/// [CR 508.1d]: https://yawgatog.com/resources/magic-rules/#R5081d
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
/// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
#[inline]
pub fn combat_rules_on<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Rules {
    if !t.can(Capability::CombatRequirements) {
        return Rules::NONE;
    }
    combat_rules_in_force(s, t, slot)
}

/// [`combat_rules_on`] in a game whose cards have a combat rule. A rule is about the creature
/// when one of these makes it:
/// - a static ability of its own whose condition holds and that it still has, about
///   [`vellum_card::Objects::This`];
/// - a static ability of an Aura or Equipment attached to it whose condition holds and that
///   the Aura or Equipment still has, about [`vellum_card::Objects::AttachedTo`];
/// - a resolved effect that started it about the creature, for as long as it lasts
///   ([`State::effect_rules_on`]).
#[cold]
#[inline(never)]
fn combat_rules_in_force<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Rules {
    let kinds = (RuleKind::OF_A_CREATURE_IN_COMBAT.iter())
        .fold(Rules::NONE, |rules, &kind| rules.union(t.rules_of(kind)));
    if kinds.is_empty() {
        return Rules::NONE;
    }
    let made_by = |maker: L::Slot, about: vellum_card::Objects| {
        let made = object_rules(s, t, maker).common(kinds);
        made.iter()
            .filter(|&id| {
                t.rule(id).what.about() == Some(about)
                    && (!s.abilities_may_be_lost() || maker_of(s, t, maker, id).is_some())
                    && own_condition_holds(s, t, maker, id)
            })
            .fold(Rules::NONE, Rules::with)
    };
    let attached = (s.battlefield().iter())
        .filter(|&&permanent| s.object(permanent).attached_to() == Some(slot))
        .fold(Rules::NONE, |rules, &permanent| {
            rules.union(made_by(permanent, vellum_card::Objects::AttachedTo))
        });
    let started = s.effect_rules_on(s.object_ref(slot)).common(kinds);
    made_by(slot, vellum_card::Objects::This)
        .union(attached)
        .union(started)
}

/// Whether each blocking restriction on `blocker` allows it to block `attacker`
/// (see [CR 509.1b]): "If any restrictions are being disobeyed, the declaration of
/// blockers is illegal." Each rule's filter is read against the attacker's current
/// characteristics. The card table accepts filters that use the blocker's words
/// or controller only when the rule comes from the blocker's own static ability.
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
#[cold]
#[inline(never)]
pub(crate) fn blocks_only_allows<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    blocker: L::Slot,
    attacker: L::Slot,
) -> bool {
    let of_kind = t.rules_of(RuleKind::BlocksOnly);
    if of_kind.is_empty() {
        return true;
    }
    combat_rules_on(s, t, blocker)
        .common(of_kind)
        .iter()
        .all(|id| {
            let Governed::BlocksOnly { attackers, .. } = t.rule(id).what else {
                unreachable!("a rule restricting a blocker's attackers");
            };
            attackers.matches(s, t, attacker, s.controller(blocker), &s.words_of(blocker))
        })
}

/// The combat rules in force for `player` ([`RuleKind::CombatLimit`] and
/// [`RuleKind::AttackCost`]): how many creatures may attack or block each combat, and what
/// attacking `player` costs (see [CR 508.1c], see [CR 508.1h]): "If any of the chosen creatures
/// require paying costs to attack, or if any optional costs to attack were chosen, the active
/// player determines the total cost to attack." They are kept current with the other rules
/// for players ([`State::rules_for`]). One test in a game whose cards have no combat rule.
///
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
/// [CR 508.1h]: https://yawgatog.com/resources/magic-rules/#R5081h
#[inline]
pub fn combat_rules_for<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Rules {
    if !t.can(Capability::CombatRequirements) {
        return Rules::NONE;
    }
    combat_player_rules(s, t, player)
}

/// [`combat_rules_for`] in a game whose cards have a combat rule.
#[cold]
#[inline(never)]
fn combat_player_rules<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Rules {
    let kinds = t
        .rules_of(RuleKind::CombatLimit)
        .union(t.rules_of(RuleKind::AttackCost));
    s.rules_for(player).common(kinds)
}

/// What one creature attacking `defending` costs its controller under the rule changes in force
/// for `defending` ([`RuleKind::AttackCost`]), as "Creatures can't attack you unless their
/// controller pays {2} for each creature they control that's attacking you." says: the sum
/// over every permanent that makes such a change for them, so two of them cost {4} a creature
/// (see [CR 508.1h]): "If any of the chosen creatures require paying costs to attack, or if any
/// optional costs to attack were chosen, the active player determines the total cost to
/// attack."
/// Zero, after one test, in a game whose cards have no combat rule. [`Full`] if the sum has
/// more of a symbol than a cost holds.
///
/// [CR 508.1h]: https://yawgatog.com/resources/magic-rules/#R5081h
#[inline]
pub(crate) fn attack_cost<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    defending: Seat,
) -> Result<ManaCost, Full> {
    let in_force = combat_rules_for(s, t, defending).common(t.rules_of(RuleKind::AttackCost));
    if in_force.is_empty() {
        return Ok(ManaCost::NONE);
    }
    attack_cost_of_makers(s, t, defending, in_force)
}

/// [`attack_cost`] while a cost to attack `defending` is in force: the permanents that make
/// one of `in_force` for them, each counted once for each such rule it makes. A rule change
/// is numbered once for the game, so the permanents are counted, not the rules.
#[cold]
#[inline(never)]
fn attack_cost_of_makers<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    defending: Seat,
    in_force: Rules,
) -> Result<ManaCost, Full> {
    let lost = s.any_abilities_lost();
    let mut total = ManaCost::NONE;
    for (maker, d) in s.permanents_with_derived() {
        // The card table accepts attack costs only for the controller of the ability.
        if d.controller != defending {
            continue;
        }
        for id in object_rules(s, t, maker).common(in_force).iter() {
            let rule = t.rule(id);
            let Governed::AttackCost(cost) = rule.what else {
                unreachable!("a rule change of the kind that makes attacking cost mana");
            };
            if (!lost || maker_of(s, t, maker, id).is_some())
                && own_condition_holds(s, t, maker, id)
            {
                total = add_checked(total, cost)?;
            }
        }
    }
    Ok(total)
}

/// Whether a static ability of some permanent says the creature in `slot` can't attack, as
/// "Creatures you control can't attack." says ([`RuleKind::CreaturesCantAttack`], see
/// [CR 508.1c]): "The active player checks each creature they control to see whether it's
/// affected by any restrictions". The filter is read for the controller of the permanent with
/// the ability, through the words of its text. One test while no card of the game says it.
///
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
#[inline]
pub(crate) fn forbidden_by_a_permanent<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> bool {
    let of_kind = t.rules_of(RuleKind::CreaturesCantAttack);
    !of_kind.is_empty() && forbidden_by_makers(s, t, slot, of_kind)
}

/// [`forbidden_by_a_permanent`] in a game whose cards can say it: the permanents whose static
/// abilities make one of `of_kind` whose condition holds and whose filter accepts the creature.
#[cold]
#[inline(never)]
fn forbidden_by_makers<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    of_kind: Rules,
) -> bool {
    let lost = s.any_abilities_lost();
    s.permanents_with_derived().any(|(maker, d)| {
        object_rules(s, t, maker).common(of_kind).iter().any(|id| {
            let Governed::Attack {
                attackers: vellum_card::Objects::All { filter, .. },
                ..
            } = t.rule(id).what
            else {
                unreachable!("a rule change of the kind that forbids a set of creatures to attack");
            };
            (!lost || maker_of(s, t, maker, id).is_some())
                && own_condition_holds(s, t, maker, id)
                && filter.matches(s, t, slot, d.controller, &s.words_of(maker))
        })
    })
}

/// `cost` paid `n` times: what `n` creatures attacking the same player cost. [`Full`] if the
/// total has more of a symbol than a cost holds.
pub(crate) fn times<N: vellum_kernel::UnsignedNumber>(
    cost: ManaCost,
    n: u64,
) -> Result<ManaCost<N>, Full> {
    if n == 0 {
        return Ok(ManaCost {
            generic: N::ZERO,
            symbols: [0; 6],
            x: 0,
            hybrid: vellum_card::Hybrid::NONE,
        });
    }
    let generic = u64::from(cost.generic)
        .checked_mul(n)
        .and_then(N::try_from_u64)
        .ok_or(Full::here())?;
    let mut symbols = [0u8; 6];
    for (dst, &src) in symbols.iter_mut().zip(cost.symbols.iter()) {
        *dst = u64::from(src)
            .checked_mul(n)
            .and_then(|v| u8::try_from(v).ok())
            .ok_or(Full::here())?;
    }
    let mut hybrid = vellum_card::Hybrid::NONE;
    for (colors, count) in cost.hybrid.pairs() {
        let pair = vellum_card::Hybrid::pair(colors).expect("a pair of a hybrid cost");
        let total = u64::from(count).checked_mul(n).ok_or(Full::here())?;
        if total > u64::from(vellum_card::Hybrid::MOST) {
            return Err(Full::here());
        }
        hybrid = hybrid.with_count(pair, u8::try_from(total).expect("bounded by Hybrid::MOST"));
    }
    let x = u64::from(cost.x)
        .checked_mul(n)
        .and_then(|v| u8::try_from(v).ok())
        .ok_or(Full::here())?;
    Ok(ManaCost {
        generic,
        symbols,
        x,
        hybrid,
    })
}

/// The two costs together, or [`Full`] where a count would not fit: a cost never saturates.
fn add_checked(a: ManaCost, b: ManaCost) -> Result<ManaCost, Full> {
    let fits = |x: u8, y: u8| x.checked_add(y).ok_or(Full::here());
    let mut sum = a;
    sum.generic = fits(a.generic, b.generic)?;
    for (i, symbol) in sum.symbols.iter_mut().enumerate() {
        *symbol = fits(a.symbols[i], b.symbols[i])?;
    }
    for (colors, n) in b.hybrid.pairs() {
        let pair = vellum_card::Hybrid::pair(colors).expect("a pair of a hybrid cost");
        let total = a.hybrid.count(pair) + n;
        if total > vellum_card::Hybrid::MOST {
            return Err(Full::here());
        }
        sum.hybrid = sum.hybrid.with_count(pair, total);
    }
    Ok(sum)
}

/// Whether a rule says `attacker` can't be blocked by creatures with greater power and
/// `blocker` has greater power ([`vellum_card::Governed::NotBlockedByGreaterPower`]), a
/// restriction on the declaration of blockers (see [CR 509.1b]): "The defending player checks
/// each creature they control to see whether it's affected by any restrictions". Power is
/// compared as blockers are declared. The rule is the attacker's own, or a static ability of
/// a permanent or of an emblem says it of the creatures its filter accepts, read for that
/// permanent's controller or the emblem's holder, as the Ring's "Your Ring-bearer ... can't be
/// blocked by creatures with greater power." is (see CR 114.4). One test while no card of the
/// game says it.
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
pub(crate) fn greater_power_cant_block<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attacker: L::Slot,
    blocker: L::Slot,
) -> bool {
    let of_kind = t.rules_of(RuleKind::NotBlockedByGreaterPower);
    !of_kind.is_empty()
        && s.power(t, blocker) > s.power(t, attacker)
        && (!combat_rules_on(s, t, attacker).common(of_kind).is_empty()
            || said_of_creatures(s, t, attacker, of_kind))
}

/// [`greater_power_cant_block`] of a rule a permanent or an emblem makes about the creatures a
/// filter accepts.
fn said_of_creatures<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attacker: L::Slot,
    of_kind: Rules,
) -> bool {
    let accepts = |id: RuleId, you: Seat, words: &vellum_card::Words| {
        matches!(t.rule(id).what, Governed::NotBlockedByGreaterPower(vellum_card::Objects::All { filter, .. })
            if filter.matches(s, t, attacker, you, words))
    };
    let lost = s.any_abilities_lost();
    let by_permanent = s.permanents_with_derived().any(|(maker, d)| {
        object_rules(s, t, maker).common(of_kind).iter().any(|id| {
            (!lost || maker_of(s, t, maker, id).is_some())
                && own_condition_holds(s, t, maker, id)
                && accepts(id, d.controller, &s.words_of(maker))
        })
    });
    by_permanent
        || s.players().in_seat_order().any(|holder| {
            s.player(holder).emblems().iter().any(|&card| {
                let rules = crate::definition::Definition::<L>::of_card(card).rules(t);
                rules
                    .common(of_kind)
                    .iter()
                    .any(|id| accepts(id, holder, &vellum_card::Words::NONE))
            })
        })
}
