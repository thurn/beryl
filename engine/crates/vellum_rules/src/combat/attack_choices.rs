//! Choices made as a creature attacks: exert ([CR 701.43]).
//!
//! The rule is [CR 701.43d]: "“You may exert [this creature] as it attacks” is an optional
//! cost to attack (see rule 508.1g). Some objects with this static ability have a triggered
//! ability that triggers “when you do” printed in the same paragraph. These abilities are
//! linked." Once the attackers are declared and tapped, the active player is asked of each
//! attacker with an exert ability, in battlefield order, whether to exert it ([`ask`],
//! [`answer`]). Only declared attackers are asked, so a creature put onto the battlefield
//! attacking is never exerted. An exerted creature carries [`ObjectMarks::EXERTED`] with the
//! seat of the player who exerted it, and its linked ability triggers at once. The untap step
//! of that player clears the mark and keeps the creature tapped if that player controls it
//! then ([`skip_exerted_untaps`]).
//!
//! Every function here is reached only in a game with [`Capability::AttackChoices`] and is
//! out of line.
//!
//! Implements: CR 701.43
//!
//! [CR 701.43]: https://yawgatog.com/resources/magic-rules/#R70143
//! [CR 701.43d]: https://yawgatog.com/resources/magic-rules/#R70143d

use vellum_card::{AbilityIx, ObjectAbility, Prompt, Purpose};
use vellum_kernel::Number as _;

use super::attack_cost::attacking;
use crate::bitboard::Bitboard;
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::stack::trigger;
use crate::state::{
    AbilityRef, ObjectMarks, Pending, PendingTrigger, State, TriggerInfo, TriggeredAbility,
};
use crate::table::{Capability, GameTable};

/// Opens the question of exerting the first declared attacker with an exert ability, if one
/// has it ([CR 508.1g]): "If there are any optional costs to attack with the chosen creatures
/// (expressed as costs a player may pay “as” a creature attacks), the active player chooses
/// which, if any, they will pay." Called once the attackers have tapped, before any cost to
/// attack is totalled (see CR 508.1h). Returns whether it opened one.
///
/// [CR 508.1g]: https://yawgatog.com/resources/magic-rules/#R5081g
#[cold]
#[inline(never)]
pub(super) fn ask<L: Layout>(s: &mut State<L>, t: &GameTable) -> bool {
    debug_assert!(t.can(Capability::AttackChoices));
    let Some(attacker) = next(s, t, None) else {
        return false;
    };
    s.ask(Pending::Exert { attacker });
    true
}

/// The question of [`Pending::Exert`]: whether the active player exerts `attacker`.
#[cold]
#[inline(never)]
pub(crate) fn decision<L: Layout>(s: &State<L>, attacker: L::Slot) -> Result<Decision<L>, Full> {
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    options.push(Opt::Yes)?;
    options.push(Opt::No)?;
    Ok(Decision::options(
        s.turn().active(),
        DecisionKind::YesNo,
        options,
        Prompt::new(Purpose::Exert),
    )
    .about(Bitboard::single(attacker)))
}

/// Answers the question of [`Pending::Exert`] about `attacker`: `yes` exerts it ([`exert`]).
/// Then the next attacker with an exert ability is asked, or, once none is left, any cost to
/// attack is paid and the attack is announced, as the declaration goes on without a choice.
#[cold]
#[inline(never)]
pub(crate) fn answer<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    attacker: L::Slot,
    yes: bool,
) -> Result<(), Full> {
    s.settle_question();
    sink.together();
    let done = answer_in_group(s, t, sink, attacker, yes);
    sink.apart();
    done
}

/// [`answer`], inside the group it opens.
fn answer_in_group<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    attacker: L::Slot,
    yes: bool,
) -> Result<(), Full> {
    if yes {
        exert(s, t, attacker)?;
    }
    if let Some(attacker) = next(s, t, Some(attacker)) {
        s.ask(Pending::Exert { attacker });
        return Ok(());
    }
    super::finish::pay_then_announce(s, t, sink)
}

/// Exerts the attacker in `attacker` ([CR 701.43a]): "To exert a permanent, you choose to have
/// it not untap during your next untap step." The mark names the player who exerts it, its
/// controller. Exerting it again before that step replaces the mark ([CR 701.43b]): "If you
/// exert a permanent more than once before your next untap step, each effect causing it not to
/// untap expires during the same untap step." Its linked "when you do" ability triggers and
/// waits, with the other triggered abilities, until a player would receive priority, so it
/// resolves before blockers are declared (see CR 603.12). One with no legal target is then
/// removed (see CR 603.3d).
///
/// [CR 701.43a]: https://yawgatog.com/resources/magic-rules/#R70143a
/// [CR 701.43b]: https://yawgatog.com/resources/magic-rules/#R70143b
fn exert<L: Layout>(s: &mut State<L>, t: &GameTable, attacker: L::Slot) -> Result<(), Full> {
    let player = s.controller(attacker);
    s.unmark(attacker, ObjectMarks::EXERT);
    s.mark(attacker, ObjectMarks::exerted_by(player))?;
    let Some((ObjectAbility::Own(_), Some(linked))) = exert_ability(s, t, attacker) else {
        return Ok(());
    };
    let (card, face) = s.definition(attacker).record(t);
    let object = s.object_ref(attacker);
    let pending = PendingTrigger {
        of: AbilityRef {
            source: Some(object),
            card,
            face,
            ability: TriggeredAbility::own(linked),
            controller: player.into(),
        },
        info: TriggerInfo::new(Some(object), player, L::Count::ZERO),
        words: None,
        batch: Default::default(),
    };
    trigger::enqueue(s, t, pending)
}

/// The next declared attacker after `after` in battlefield order, or the first with `None`,
/// whose abilities now include an exert ability.
fn next<L: Layout>(s: &State<L>, t: &GameTable, after: Option<L::Slot>) -> Option<L::Slot> {
    let attackers = attacking(s);
    let mut past = after.is_none();
    for &slot in s.battlefield() {
        if !past {
            past = Some(slot) == after;
            continue;
        }
        if attackers.contains(slot) && exert_ability(s, t, slot).is_some() {
            return Some(slot);
        }
    }
    None
}

/// The exert ability of the permanent in `slot`, where among its abilities it is, and its
/// linked ability, if it has one ([`vellum_card::Ability::exert`]).
fn exert_ability<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<(ObjectAbility, Option<AbilityIx>)> {
    (s.abilities(t, slot)).find_map(|(at, ability)| Some((at, ability.exert_linked()?)))
}

/// The exerted permanents whose exerter's untap step this is ([CR 701.43a]): "you choose to
/// have it not untap during your next untap step." This step clears each one's mark, whoever
/// controls it, and returns those the active player controls that are tapped, which stay
/// tapped. A creature exerted by a player who controlled it only until end of turn untaps in
/// its owner's untap step as usual, and one that is already untapped just loses its mark.
/// Called only in a game with [`Capability::AttackChoices`].
///
/// [CR 701.43a]: https://yawgatog.com/resources/magic-rules/#R70143a
#[cold]
#[inline(never)]
pub(crate) fn skip_exerted_untaps<L: Layout>(s: &mut State<L>) -> Bitboard<L::Slot> {
    let exerted = s.marked(ObjectMarks::EXERTED);
    let active = s.turn().active();
    let mut skipped = Bitboard::EMPTY;
    if exerted.is_empty() {
        return skipped;
    }
    let mut i = 0;
    while i < s.battlefield().len() {
        let slot = s.battlefield()[i];
        i += 1;
        if !exerted.contains(slot) || s.marks(slot).exerter() != Some(active) {
            continue;
        }
        s.unmark(slot, ObjectMarks::EXERT);
        if s.controller(slot) == active && s.object(slot).is_tapped() {
            skipped.insert(slot);
        }
    }
    skipped
}
