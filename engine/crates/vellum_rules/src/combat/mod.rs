//! Combat: declaring attackers and blockers one pick at a time, assigning combat damage
//! and ending combat (architecture §11, decision D8).
//!
//! Declarations and damage divisions are explicit machines whose step lives in
//! [`Pending`]; every candidate offered is legal, so a declaration never has to be undone
//! (CR 508.1, 509.1 return the game to before an illegal one).
//!
//! Implements: CR 506.2, CR 506.4, CR 508.1, CR 508.3a, CR 509.1, CR 509.3a, CR 702.3b, CR 702.9b, CR 702.10b, CR 702.28b

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::card::{Keywords, Part, Prompt, Purpose, Types};
use crate::continuous::rule_change;
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::engine::{collapse, interchangeable};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{EventKind, Sink};
use crate::replacement::protection;
use crate::state::{AttackTarget, CombatRole, Count, Pending, State, Tracker, TurnStep};
use crate::table::{Capability, GameTable};
use vellum_kernel::reference::Permanent;

mod assignment;
pub(crate) mod attack_cost;
pub(crate) mod attacks_player;
mod banding;
mod blocks;
pub mod damage;
pub(super) mod defenders;
mod evasion;
mod finish;
pub(crate) mod requirements;
pub(super) mod stacks;

pub use assignment::first_strike_step;
pub use assignment::{assigner, preferred_damage};
pub use assignment::{begin_damage, divide};
pub(crate) use assignment::{division_decision, exact_decision};
pub use defenders::blocking_player;
use finish::finish_attack;

fn has<L: Layout>(s: &State<L>, slot: L::Slot, keyword: Keywords) -> bool {
    s.derived(slot).keywords.contains(keyword)
}

/// Whether the object in `slot` is attacking or blocking.
fn in_combat_now<L: Layout>(s: &State<L>, slot: L::Slot) -> bool {
    !matches!(s.object(slot).combat(), CombatRole::None)
}

/// The creatures blocking an attacker.
fn blockers_of<L: Layout>(s: &State<L>, attacker: L::Slot) -> Bitboard<L::Slot> {
    s.battlefield()
        .iter()
        .copied()
        .filter(|&slot| s.object(slot).blocks(attacker))
        .collect()
}

/// The active player's creatures that can still be declared as attackers.
///
/// [CR 508.1a](https://yawgatog.com/resources/magic-rules/#R5081a): "The active player chooses
/// which creatures that they control, if any, will attack. The chosen creatures must be untapped,
/// they can't also be battles, and each one must either have haste or have been controlled by the
/// active player continuously since the turn began."
/// [CR 702.10b](https://yawgatog.com/resources/magic-rules/#R70210b): "If a creature has haste,
/// it can attack even if it hasn't been controlled by its controller continuously since their
/// most recent turn began."
/// [CR 702.3b](https://yawgatog.com/resources/magic-rules/#R7023b): "A creature with defender
/// can't attack." Only a game with a card that has or grants defender sets
/// [`Capability::CombatRequirements`], so no other game reads the keyword here.
///
/// Nor may a creature that a restriction keeps from attacking every player it could
/// ([`rule_change::cant_attack`]), read only when some card of the game says one
/// (`restricted`, [`rule_change::attacks_restricted`]). In a two-player game every
/// planeswalker it could attack is the one defending player's, so a restriction read for that
/// player is the whole check.
fn eligible_attackers<'a, L: Layout, const NEW_COMBAT: bool>(
    s: &'a State<L>,
    t: &'a GameTable,
) -> impl Iterator<Item = L::Slot> + 'a {
    let active = s.turn().active();
    let restricted = rule_change::attacks_restricted(t);
    // A game with no attack restriction and no card with defender asks each creature one
    // test here, and the rest is out of line, so the loop stays small enough to inline.
    let gated = restricted || t.can(Capability::CombatRequirements);
    s.permanents_with_derived()
        .filter_map(move |(slot, derived)| {
            let o = s.object(slot);
            (derived.controller == active
                && derived.types.contains(Types::CREATURE)
                && !o.is_tapped()
                && (!o.is_summoning_sick() || derived.keywords.contains(Keywords::HASTE))
                && (NEW_COMBAT || !o.is_attacking())
                && !(gated && kept_from_attacking(s, t, slot, restricted)))
            .then_some(slot)
        })
}

/// Whether defender ([CR 702.3b]: "A creature with defender can't attack.") or a restriction a
/// card of the game says (`restricted`, [`rule_change::cant_attack`]) keeps the creature in
/// `slot` from attacking. No creature has defender in a game without
/// [`Capability::CombatRequirements`], so [`eligible_attackers`] asks only behind it.
///
/// [CR 702.3b]: https://yawgatog.com/resources/magic-rules/#R7023b
#[cold]
#[inline(never)]
fn kept_from_attacking<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    restricted: bool,
) -> bool {
    s.derived(slot).keywords.contains(Keywords::DEFENDER)
        || (restricted && rule_change::cant_attack(s, t, slot))
}

/// Whether the active player has a creature that can attack now, so that declaring attackers
/// is a decision.
pub fn can_declare_attackers<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    eligible_attackers::<L, false>(s, t).next().is_some()
}

/// Why the viewer's creature in `slot` can't be declared as an attacker now, for a client to
/// say why clicking it does nothing ([CR 508.1a], [CR 508.1c]; see [CR 302.6]). None if it can
/// attack, is already attacking, or is not a creature the viewer controls on the battlefield.
/// A creature with defender can't attack ([CR 702.3b]): "A creature with defender can't
/// attack."
///
/// [CR 702.3b]: https://yawgatog.com/resources/magic-rules/#R7023b
/// [CR 508.1a]: https://yawgatog.com/resources/magic-rules/#R5081a
/// [CR 508.1c]: https://yawgatog.com/resources/magic-rules/#R5081c
/// [CR 302.6]: https://yawgatog.com/resources/magic-rules/#R3026
pub fn attack_refusal<L: Layout>(
    obs: crate::observation::Observation<'_, L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<crate::decision::Refusal<L>> {
    let (s, player) = (obs.shown(), obs.viewer());
    let (_, derived) = s
        .permanents_with_derived()
        .find(|&(perm, _)| perm == slot)?;
    if derived.controller != player || !derived.types.contains(Types::CREATURE) {
        return None;
    }
    let o = s.object(slot);
    if o.is_attacking() {
        return None;
    }
    if o.is_tapped() {
        return Some(crate::decision::Refusal::Tapped);
    }
    if o.is_summoning_sick() && !derived.keywords.contains(Keywords::HASTE) {
        return Some(crate::decision::Refusal::SummoningSickness);
    }
    if t.can(Capability::CombatRequirements) && derived.keywords.contains(Keywords::DEFENDER) {
        return Some(crate::decision::Refusal::CantAttack);
    }
    if rule_change::attacks_restricted(t) {
        return rule_change::attack_refusal(s, t, slot);
    }
    None
}

/// Whether a later combat would offer an attack from this position. Current combat roles
/// expire before that combat begins (see [CR 511.3]): "all creatures, battles, and planeswalkers
/// are removed from combat."
///
/// [CR 511.3]: https://yawgatog.com/resources/magic-rules/#R5113
pub(crate) fn can_attack_in_later_combat<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    eligible_attackers::<L, true>(s, t).next().is_some()
}

/// The declare attackers step's turn-based action begins ([CR 508.1]): "First, the active player
/// declares attackers. This turn-based action doesn't use the stack."
///
/// [CR 508.1]: https://yawgatog.com/resources/magic-rules/#R5081
pub(crate) fn begin_attackers<L: Layout>(s: &mut State<L>, t: &GameTable) {
    if can_declare_attackers(s, t) {
        s.ask(Pending::DeclareAttackers { attacker: None });
    }
}

/// The next pick of the attack declaration: a creature or done, or, for the creature just
/// chosen, what it attacks.
///
/// [CR 508.1b](https://yawgatog.com/resources/magic-rules/#R5081b): the active player "announces
/// which player, planeswalker, or battle each of the chosen creatures is attacking." Offered only
/// when the defending player controls a planeswalker; otherwise the one candidate is applied
/// silently (§7.2).
pub fn attack_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attacker: Option<L::Slot>,
) -> Result<Decision<L>, Full> {
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let (player, kind, part) = if attacker.is_none() {
        if t.can(Capability::CombatRequirements) {
            requirements::attack_options(s, t, &mut list)?;
        } else {
            list.push(Opt::Done)?;
            let eligible: Bitboard<L::Slot> = eligible_attackers::<L, false>(s, t).collect();
            let attackers = collapse(s, eligible);
            let groups = s.profile().group_picks.contains(s.turn().active())
                && eligible.count() > attackers.count()
                && attack_targets(s)?.len() == 1;
            Candidates::<L>::extend_options(&mut list, attackers, |out, slot| {
                out.push(Opt::attack(slot))?;
                if stacks::offers_attack_all(s, eligible, slot, groups) {
                    out.push(Opt::AttackAll(slot))?;
                }
                Ok(())
            })?;
            if t.can(Capability::Banding) {
                banding::append_attack_options(s, t, attackers, &mut list, |_, _| Ok(true))?;
            }
        }
        (s.turn().active(), DecisionKind::Attacker, Part::Pick)
    } else {
        list = attack_targets(s)?;
        if attack_cost::possible(t) {
            attack_cost::keep_payable_targets(s, t, &mut list)?;
        }
        // A goaded creature attacks a player other than a goader if able (see CR 701.15b), and
        // a creature required to attack some players attacks one of them if able (see
        // CR 508.1d).
        if let Some(attacker) = attacker
            && t.can(Capability::CombatRequirements)
            && !(t.rules_of(crate::state::RuleKind::Goaded))
                .union(t.rules_of(crate::state::RuleKind::MustAttack))
                .is_empty()
        {
            crate::actions::goad::keep_targets(s, t, attacker, &mut list)?;
        }
        (s.turn().active(), DecisionKind::AttackTarget, Part::Aim)
    };
    Ok(Decision {
        player,
        decider: player,
        kind,
        candidates: Candidates::Options(list),
        // The creature just chosen is the one being aimed.
        prompt: Prompt::new(Purpose::Attack).part(part),
        about: attacker.map_or(Bitboard::EMPTY, Bitboard::single),
        filter: None,
    })
}

/// The eligible attackers interchangeable with the one in `slot` (§7.2), `slot` included: the
/// creatures [`Opt::AttackAll`] declares.
fn class_of<L: Layout>(
    s: &State<L>,
    eligible: Bitboard<L::Slot>,
    slot: L::Slot,
) -> Bitboard<L::Slot> {
    eligible.filter(|e| e == slot || interchangeable(s, slot, e))
}

/// What a creature can attack ([CR 506.2]): "that player, planeswalkers they control, and
/// battles they protect may be attacked." The player options come before the planeswalkers:
/// [`Opt::Defender`]`(None)` for the one defending player of a game of two, or one
/// [`Opt::AttackPlayer`] for each defending player of a game with more (see CR 802.3).
/// [`Full`] if the planeswalkers are more than a fixed layout's list of options holds.
///
/// [CR 506.2]: https://yawgatog.com/resources/magic-rules/#R5062
pub(crate) fn attack_targets<L: Layout>(s: &State<L>) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let defending = s.defending_players();
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if defending.count() > 1 {
        defenders::push_players(s, defending, &mut list)?;
    } else {
        list.push(Opt::Defender(None))?;
    }
    for (slot, derived) in s.permanents_with_derived() {
        if derived.types.contains(Types::PLANESWALKER) && defending.contains(derived.controller) {
            list.push(Opt::Defender(Some(slot)))?;
        }
    }
    Ok(list)
}

/// Applies one pick of the attack declaration.
pub(crate) fn attack<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    opt: Opt<L>,
) -> Result<(), Full> {
    match opt {
        Opt::Attack { slot, band: None } => {
            let slot = stacks::peel_one_if_stacked(s, slot)?;
            declare_attacker(s, t, s.permanent_at(slot).expect("a declared attacker"))?;
            s.ask(Pending::DeclareAttackers {
                attacker: Some(slot),
            });
            Ok(())
        }
        Opt::AttackAll(slot) => stacks::attack_all(s, t, slot),
        Opt::Attack {
            slot,
            band: Some(first),
        } => {
            let slot = stacks::peel_one_if_stacked(s, slot)?;
            banding::attack(
                s,
                t,
                s.permanent_at(slot).expect("a declared attacker"),
                first,
            )
        }
        Opt::Defender(target) => {
            let Pending::DeclareAttackers {
                attacker: Some(attacker),
            } = *s.pending()
            else {
                unreachable!("an attack target without an attacker");
            };
            if let Some(target) = target {
                let attacker = s.permanent_at(attacker).expect("a declared attacker");
                s.choose_attacked(attacker, AttackTarget::Planeswalker(target));
            }
            s.ask(Pending::DeclareAttackers { attacker: None });
            Ok(())
        }
        Opt::AttackPlayer(player) => {
            let Pending::DeclareAttackers {
                attacker: Some(attacker),
            } = *s.pending()
            else {
                unreachable!("an attack target without an attacker");
            };
            let attacker = s.permanent_at(attacker).expect("a declared attacker");
            s.choose_attacked(attacker, AttackTarget::Player(player));
            s.ask(Pending::DeclareAttackers { attacker: None });
            Ok(())
        }
        Opt::Pass
        | Opt::PlayLand(_)
        | Opt::Play
        | Opt::Draw
        | Opt::Keep
        | Opt::Mulligan
        | Opt::ConvokeHybrid { .. }
        | Opt::FreeMulligan
        | Opt::Trigger(_)
        | Opt::Yes
        | Opt::No
        | Opt::Done
        | Opt::Block(_)
        | Opt::Lethal(_)
        | Opt::Cast { .. }
        | Opt::Activate { .. }
        | Opt::Mana { .. }
        | Opt::Pool(_)
        | Opt::Number(_)
        | Opt::Plan(_)
        | Opt::Player(_)
        | Opt::Ability(_)
        | Opt::Object(_)
        | Opt::TurnFaceUp(_)
        | Opt::Companion => finish_attack(s, t, sink),
    }
}

/// Makes the chosen creature an attacker. Under [CR 508.1k], "Each chosen creature still
/// controlled by the active player becomes an attacking creature."
///
/// [CR 508.1k]: https://yawgatog.com/resources/magic-rules/#R5081k
#[inline]
fn declare_attacker<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    attacker: Permanent<L>,
) -> Result<(), Full> {
    let mut defending = s.players_in_turn_order(s.defending_players());
    let player = defending.next().expect("combat has a defending player");
    s.declare_attacker(attacker, player);
    // See CR 508.4: creatures put onto the battlefield attacking never "attacked"
    // for effects. Only a declaration pick records the turn's attack history.
    s.track(t, Tracker::AttackedThisTurn, attacker);
    let count = stacks::attacker_count(s, attacker.slot())?;
    s.count_by(t, Count::AttackersDeclared, s.turn().active(), count)
}

/// Whether `blocker` may block `attacker`: an attacker attacking the blocker's controller or a
/// planeswalker they control (one attacking nothing can't be blocked; see CR 802.4a), within
/// its evasion: flying, shadow, its protection, and the keywords of
/// [`Keywords::LIMITS_BLOCKERS`] (landwalk, fear, intimidate, skulk and horsemanship,
/// [`evasion::evaded`]).
///
/// [CR 509.1a](https://yawgatog.com/resources/magic-rules/#R5091a): "For each of the chosen
/// creatures, the defending player chooses one creature for it to block that's attacking that
/// player, a planeswalker they control, or a battle they protect."
///
/// [CR 702.9b](https://yawgatog.com/resources/magic-rules/#R7029b): "A creature with flying can't
/// be blocked except by creatures with flying and/or reach."
///
/// [CR 702.28b](https://yawgatog.com/resources/magic-rules/#R70228b): "A creature
/// with shadow can’t be blocked by creatures without shadow, and a creature without shadow
/// can’t be blocked by creatures with shadow."
///
/// See [CR 702.16f](https://yawgatog.com/resources/magic-rules/#R70216f): "Attacking creatures with
/// protection can’t be blocked by creatures that have the stated quality."
pub fn can_block<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    blocker: L::Slot,
    attacker: L::Slot,
) -> bool {
    let Some(target) = s.object(attacker).attack_target() else {
        return false;
    };
    if !matches!(
        target,
        AttackTarget::Player(_) | AttackTarget::Planeswalker(_)
    ) {
        return false;
    }
    if L::Slot::PLAYERS > 2 && !defenders::attacks(s, target, s.controller(blocker)) {
        return false;
    }
    let evasion = s.derived(attacker).keywords;
    (!evasion.contains(Keywords::FLYING)
        || has(s, blocker, Keywords::FLYING)
        || has(s, blocker, Keywords::REACH))
        && !(evasion.intersects(Keywords::LIMITS_BLOCKERS)
            && evasion::evaded(s, t, evasion, target, attacker, blocker))
        && (!t.can(Capability::Shadow)
            || evasion.contains(Keywords::SHADOW) == has(s, blocker, Keywords::SHADOW))
        && !protection::protected(s, t, attacker, blocker)
        && !(t.can(Capability::CombatRequirements) && unblockable(s, t, attacker, blocker))
}

/// Whether a rule says the attacker can't be blocked ([`vellum_card::Governed::BeBlocked`]),
/// or not by `blocker` for its greater power, a restriction on the declaration of blockers
/// (see [CR 509.1b]): "The defending player checks each creature they control to see whether
/// it's affected by any restrictions".
///
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
#[cold]
#[inline(never)]
fn unblockable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attacker: L::Slot,
    blocker: L::Slot,
) -> bool {
    let kind = t.rules_of(crate::state::RuleKind::BeBlocked);
    (!kind.is_empty()
        && !crate::continuous::combat_rules::combat_rules_on(s, t, attacker)
            .common(kind)
            .is_empty())
        || crate::continuous::combat_rules::greater_power_cant_block(s, t, attacker, blocker)
}

/// Untapped creatures of the defending player `player` that can still be assigned a block.
/// A rule change can lift the limit of one block or prevent blocking altogether.
///
/// [CR 509.1a](https://yawgatog.com/resources/magic-rules/#R5091a): "The defending player chooses
/// which creatures they control, if any, will block. The chosen creatures must be untapped and they
/// can't also be battles."
fn eligible_blockers<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    player: Seat,
) -> impl Iterator<Item = L::Slot> + 'a {
    eligible_blockers_with(s, t, player, move |blocker, already_blocking| {
        s.battlefield().iter().copied().any(|attacker| {
            (!already_blocking || !s.object(blocker).blocks(attacker))
                && can_block(s, t, blocker, attacker)
        })
    })
}

/// Applies the defending creature's restrictions before asking whether it has a target.
fn eligible_blockers_with<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    player: Seat,
    has_target: impl Fn(L::Slot, bool) -> bool + 'a,
) -> impl Iterator<Item = L::Slot> + 'a {
    s.permanents_with_derived()
        .filter_map(move |(slot, derived)| {
            if derived.controller != player || !derived.types.contains(Types::CREATURE) {
                return None;
            }
            let o = s.object(slot);
            let can = !o.is_tapped()
                && if o.is_blocking() {
                    rule_change::multiple_blocks_possible(t)
                        && can_block_again(s, t, slot)
                        && has_target(slot, true)
                } else {
                    !rule_change::cant_block(s, t, slot) && has_target(slot, false)
                };
            can.then_some(slot)
        })
}

/// Whether the creature can add a block to those already declared (see CR 509.1a).
#[cold]
#[inline(never)]
fn can_block_again<L: Layout>(s: &State<L>, t: &GameTable, blocker: L::Slot) -> bool {
    rule_change::can_block_any_number(s, t, blocker) && !rule_change::cant_block(s, t, blocker)
}

/// Whether some defending player has a creature that can block now, so that declaring
/// blockers is a decision.
pub(crate) fn can_declare_blockers<L: Layout>(s: &State<L>, t: &GameTable) -> bool {
    defenders::next_blocking_player(s, t, PlayerSet::NOBODY).is_some()
}

/// Whether the defending player `player` has a creature that can block now.
fn can_declare_blockers_as<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    if t.can(Capability::CombatRequirements) {
        return requirements::can_declare_blockers(s, t, player);
    }
    eligible_blockers(s, t, player).next().is_some()
}

/// The declare blockers step's turn-based action begins ([CR 509.1]): "First, the defending player
/// declares blockers. This turn-based action doesn't use the stack." With more than one
/// defending player, the first who can block declares first (see CR 802.4).
///
/// [CR 509.1]: https://yawgatog.com/resources/magic-rules/#R5091
pub(crate) fn begin_blockers<L: Layout>(s: &mut State<L>, t: &GameTable) {
    if let Some((_, done)) = defenders::next_blocking_player(s, t, PlayerSet::NOBODY) {
        s.ask(Pending::DeclareBlockers {
            blocker: None,
            done,
        });
    }
}

/// The next pick of the block declaration: a creature or done, or, for the creature just
/// chosen, the attacker it blocks. Evasion prunes both. If the game has extra
/// blocking restrictions or requirements, each pick must leave a legal completion
/// that obeys the most requirements (see CR 509.1b, see CR 509.1c).
pub fn block_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    blocker: Option<L::Slot>,
) -> Result<Decision<L>, Full> {
    if let Some(blocker) = blocker {
        let player = s.controller(blocker);
        let candidates = if t.can(Capability::CombatRequirements) {
            requirements::block_targets(s, t, blocker)
        } else {
            let legal = s
                .battlefield()
                .iter()
                .copied()
                .filter(|&a| can_block(s, t, blocker, a));
            let attackers = if rule_change::multiple_blocks_possible(t) {
                legal.filter(|&a| !s.object(blocker).blocks(a)).collect()
            } else {
                legal.collect()
            };
            collapse(s, attackers)
        };
        return Ok(Decision {
            player,
            decider: player,
            kind: DecisionKind::BlockTarget,
            candidates: Candidates::Objects(candidates),
            // The creature just chosen is the one being aimed.
            prompt: Prompt::new(Purpose::Block).part(Part::Aim),
            about: Bitboard::single(blocker),
            filter: None,
        });
    }
    let player = blocking_player(s).expect("a block declaration has a defending player");
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    if t.can(Capability::CombatRequirements) {
        requirements::block_options(s, t, player, &mut list)?;
    } else {
        list.push(Opt::Done)?;
        let able = eligible_blockers(s, t, player).collect();
        Candidates::<L>::extend_options(&mut list, collapse(s, able), |out, slot| {
            out.push(Opt::Block(slot))
        })?;
    }
    Ok(Decision {
        player,
        decider: player,
        kind: DecisionKind::Blocker,
        candidates: Candidates::Options(list),
        prompt: Prompt::new(Purpose::Block),
        about: Bitboard::EMPTY,
        filter: None,
    })
}

/// Chooses the next blocker or finishes the declaration ([CR 509.1a]):
/// "The defending player chooses which creatures they control, if any, will block."
///
/// [CR 509.1a]: https://yawgatog.com/resources/magic-rules/#R5091a
pub fn choose_blocker<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    option: Opt<L>,
) -> Result<(), Full> {
    match option {
        Opt::Block(slot) => {
            let slot = stacks::peel_one_if_stacked(s, slot)?;
            block_with(s, s.permanent_at(slot).expect("a declared blocker"));
            Ok(())
        }
        Opt::Pass
        | Opt::PlayLand(_)
        | Opt::Play
        | Opt::Draw
        | Opt::Keep
        | Opt::Mulligan
        | Opt::ConvokeHybrid { .. }
        | Opt::FreeMulligan
        | Opt::Trigger(_)
        | Opt::Yes
        | Opt::No
        | Opt::Done
        | Opt::Attack { .. }
        | Opt::AttackAll(_)
        | Opt::Defender(_)
        | Opt::AttackPlayer(_)
        | Opt::Lethal(_)
        | Opt::Cast { .. }
        | Opt::Activate { .. }
        | Opt::Mana { .. }
        | Opt::Pool(_)
        | Opt::Number(_)
        | Opt::Plan(_)
        | Opt::Player(_)
        | Opt::Ability(_)
        | Opt::Object(_)
        | Opt::TurnFaceUp(_)
        | Opt::Companion => finish_blocks(s, t, sink),
    }
}

/// Declares a blocker, whose attacker is the next pick.
///
/// [CR 509.1g](https://yawgatog.com/resources/magic-rules/#R5091g): "Each chosen creature still
/// controlled by the defending player becomes a blocking creature."
fn block_with<L: Layout>(s: &mut State<L>, blocker: Permanent<L>) {
    if !s.object(blocker.slot()).is_blocking() {
        s.declare_blocker(blocker);
    }
    s.ask(Pending::DeclareBlockers {
        blocker: Some(blocker.slot()),
        done: defenders::done(s),
    });
}

/// Has the blocker just declared block `attacker`.
///
/// [CR 509.1h](https://yawgatog.com/resources/magic-rules/#R5091h): "An attacking creature with one
/// or more creatures declared as blockers for it becomes a blocked creature". It becomes blocked as
/// soon as its first blocker is chosen, so a blocked and an unblocked attacker are never offered as
/// interchangeable to the next blocker.
pub fn block_attacker<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    attacker: L::Slot,
) -> Result<(), Full> {
    let Pending::DeclareBlockers {
        blocker: Some(blocker),
        done,
    } = *s.pending()
    else {
        unreachable!("a block target without a blocker");
    };
    let attacker = stacks::peel_one_if_stacked(s, attacker)?;
    let blocker = s.permanent_at(blocker).expect("a declared blocker");
    let attacker = s.permanent_at(attacker).expect("a declared attacker");
    s.block(blocker, attacker)?;
    if t.can(Capability::Banding) && !t.can(Capability::CombatRequirements) {
        banding::spread_block(s, blocker, attacker)?;
    }
    s.ask(Pending::DeclareBlockers {
        blocker: None,
        done,
    });
    Ok(())
}

/// Finishes the block declaration, and says what was declared: each blocker and the creature it
/// blocks, in the order the blockers entered the battlefield, as one group ([CR 509.1]: "First, the
/// defending player declares blockers. This turn-based action doesn't use the stack."). Once
/// the declaration is complete ([CR 509.1i]), "Any abilities that trigger on blockers being
/// declared trigger." Only games with a listener for blocks look for those triggers.
///
/// With more than one defending player, each declares in turn (see CR 802.4): finishing one
/// player's declaration opens the next one's, and only the last finishes the declaration.
///
/// When [`Capability::CombatRequirements`] is set, banding spreads declared blocks to other band
/// members here (see [CR 702.22h]), after the declaration has been checked against requirements
/// and restrictions ([CR 509.1b], [CR 509.1c]).
///
/// [CR 509.1]: https://yawgatog.com/resources/magic-rules/#R5091
/// [CR 509.1b]: https://yawgatog.com/resources/magic-rules/#R5091b
/// [CR 509.1c]: https://yawgatog.com/resources/magic-rules/#R5091c
/// [CR 509.1i]: https://yawgatog.com/resources/magic-rules/#R5091i
/// [CR 702.22h]: https://yawgatog.com/resources/magic-rules/#R70222h
pub fn finish_blocks<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let done = defenders::done(s);
    s.settle_question();
    if s.defending_players().count() > 1 && defenders::ask_next(s, t, done) {
        return Ok(());
    }
    if t.can(Capability::BlockDeclarationRules) {
        block_declaration_rules(s, t)?;
    }
    if sink.records() {
        blocks::note_blocks(s, sink);
    }
    Ok(())
}

/// Runs the optional steps after the declaration, spreading blocks before matching triggers.
#[cold]
#[inline(never)]
fn block_declaration_rules<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    if t.can(Capability::Banding) && t.can(Capability::CombatRequirements) {
        banding::spread_blocks(s)?;
    }
    if t.listens_anywhere().hears(EventKind::Block) {
        blocks::match_blocks(s, t)?;
    }
    if t.listens_anywhere().hears(EventKind::Blocked) {
        blocks::raise_blocked_pairs(s, t)?;
    }
    Ok(())
}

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
        let (attacker, walker) = match s.object(slot).combat() {
            CombatRole::None => continue,
            CombatRole::Attacking {
                target: AttackTarget::Planeswalker(walker),
                ..
            } => (true, Some(*walker)),
            CombatRole::Attacking { .. } => (true, None),
            CombatRole::Blocking { .. } => (false, None),
        };
        let changed = |controller: Seat| {
            if attacker {
                controller != attacking
            } else {
                !defending.contains(controller)
            }
        };
        if !s.derived(slot).types.contains(Types::CREATURE) || changed(s.controller(slot)) {
            let permanent = s.permanent_at(slot).expect("a permanent in combat");
            s.remove_from_combat(permanent);
        } else if let Some(walker) = walker
            && (!defending.contains(s.controller(walker))
                || !s.derived(walker).types.contains(Types::PLANESWALKER))
        {
            let attacker = s.permanent_at(slot).expect("an attacking permanent");
            s.choose_attacked(attacker, AttackTarget::Removed);
        }
    }
}

/// Whether the game is in the combat phase, after attackers may have been declared.
pub(crate) fn in_combat(step: TurnStep) -> bool {
    matches!(
        step,
        TurnStep::DeclareAttackers
            | TurnStep::DeclareBlockers
            | TurnStep::FirstStrikeDamage
            | TurnStep::CombatDamage
            | TurnStep::EndOfCombat
    )
}
