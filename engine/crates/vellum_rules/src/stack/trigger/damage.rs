//! Triggers on damage: from the source ("whenever this deals damage", "deals combat damage to a
//! player") and from the recipient ("whenever this creature is dealt damage", "whenever you're
//! dealt damage", "whenever a creature deals damage to you").
//!
//! Implements: none. Matches damage triggers under the rules its parent module declares.

use vellum_card::{CombatDamageRecipient, DamageTaker};
use vellum_kernel::Number as _;
use vellum_kernel::listener::{ClassifiedTrigger, DamageTrigger};

use super::subject::MatchSubject;
use super::{fire_through, visit_kind};
use crate::card::{Players, TriggerEvent, Types, Words};
use crate::filter::is_for;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small};
use crate::replacement::event::{Event, EventKind, MatchedEvent, Recipient};
use crate::state::{ObjectRef, State, TriggerInfo};
use crate::table::GameTable;

/// What a damage event says, for the source's and the recipient's triggers alike.
#[derive(Clone, Copy)]
pub(super) struct Dealt<L: Layout> {
    pub(super) source: ObjectRef<L>,
    pub(super) to: Recipient<L>,
    pub(super) amount: L::Count,
    pub(super) combat: bool,
}

/// The source's side: "whenever this deals damage", with the source as the trigger's object,
/// "whenever this deals combat damage to a player", with the player (or the controller of
/// the planeswalker) as its player, and "whenever this deals damage to a player", combat
/// damage or not, with the player dealt the damage as its player.
pub(super) fn source_side<L: Layout>(
    s: &State<L>,
    subject: &MatchSubject<'_, L>,
    whose: &Players,
    you: Seat,
    kind: DamageTrigger,
    dealt: Dealt<L>,
    words: impl Fn() -> Words,
) -> Option<TriggerInfo<L>> {
    let Dealt {
        source,
        to,
        amount,
        combat,
    } = dealt;
    let whose = |player: Seat| is_for(whose, player, you);
    match kind {
        DamageTrigger::DealsDamage => subject
            .matches(source, words)
            .then(|| TriggerInfo::new(Some(source), you, amount)),
        DamageTrigger::DealsCombatDamageToPlayer(recipient) if combat => match to {
            Recipient::Player(player) if whose(player) && subject.matches(source, &words) => {
                Some(TriggerInfo::new(Some(source), player, amount))
            }
            Recipient::Permanent(object)
                if recipient == CombatDamageRecipient::PlayerOrPlaneswalker =>
            {
                planeswalker_controller(s, object)
                    .filter(|&player| whose(player) && subject.matches(source, &words))
                    .map(|player| TriggerInfo::new(Some(source), player, amount))
            }
            Recipient::Player(_) | Recipient::Permanent(_) => None,
        },
        DamageTrigger::DealsCombatDamageToPlayer(_) => None,
        // "Whenever this deals damage to a player", combat damage or not (see CR 120.1).
        DamageTrigger::DealsDamageToPlayer => match to {
            Recipient::Player(player) if whose(player) && subject.matches(source, &words) => {
                Some(TriggerInfo::new(Some(source), player, amount))
            }
            Recipient::Player(_) | Recipient::Permanent(_) => None,
        },
    }
}

/// The controller of a planeswalker dealt combat damage. Check the recipient's types
/// after the event ([CR 603.10]): "continuous effects that exist at that time are used to
/// determine what the trigger conditions are and what the objects involved in the event
/// look like."
///
/// [CR 603.10]: https://yawgatog.com/resources/magic-rules/#R60310
#[cold]
#[inline(never)]
fn planeswalker_controller<L: Layout>(s: &State<L>, object: ObjectRef<L>) -> Option<Seat> {
    (s.permanent(object).is_some() && s.derived(object.slot).types.contains(Types::PLANESWALKER))
        .then(|| s.controller(object.slot))
}

/// The recipient's side ([`TriggerEvent::IsDealtDamage`]): the permanent dealt the damage,
/// with its controller; the player dealt it; or the source that dealt it to the player. Which
/// occurrences of an event are offered to which form is [`dealt_damage`]'s and
/// [`match_combat_dealt`]'s choice, so this reads only what the occurrence says.
#[expect(
    clippy::too_many_arguments,
    reason = "the trigger's parts and the event's, as the other arms of the matcher read them"
)]
pub(super) fn recipient_side<L: Layout>(
    s: &State<L>,
    subject: &MatchSubject<'_, L>,
    whose: &Players,
    you: Seat,
    taker: DamageTaker,
    combat_only: bool,
    dealt: Dealt<L>,
    words: impl Fn() -> Words,
) -> Option<TriggerInfo<L>> {
    if combat_only && !dealt.combat {
        return None;
    }
    let whose = |player: Seat| is_for(whose, player, you);
    match (taker, dealt.to) {
        (DamageTaker::Permanent, Recipient::Permanent(object)) => subject
            .matches(object, words)
            .then(|| TriggerInfo::new(Some(object), s.controller(object.slot), dealt.amount)),
        (DamageTaker::Player, Recipient::Player(player)) => {
            whose(player).then(|| TriggerInfo::new(None, player, dealt.amount))
        }
        (DamageTaker::PlayerBySource, Recipient::Player(player)) => (whose(player)
            && subject.matches(dealt.source, &words))
        .then(|| TriggerInfo::new(Some(dealt.source), player, dealt.amount)),
        (DamageTaker::Permanent, Recipient::Player(_))
        | (DamageTaker::Player | DamageTaker::PlayerBySource, Recipient::Permanent(_)) => None,
    }
}

/// The form of a recipient-side trigger, or `None` for any other trigger.
#[inline]
fn taker(event: TriggerEvent) -> Option<DamageTaker> {
    match ClassifiedTrigger::classify(event) {
        Ok(ClassifiedTrigger::DealtDamage { to, .. }) => Some(to),
        _ => None,
    }
}

/// [`super::match_event`] for a damage event, as its recipient sees it: out of line, since only
/// a game with an ability that triggers on being dealt damage looks.
///
/// Noncombat damage is one event for each source and recipient, so all three forms match it.
/// Combat damage is matched here only by the form that counts each source,
/// [`DamageTaker::PlayerBySource`] ("a source deals damage to you" triggers once for each
/// source). The other two count each recipient once for all the combat damage of a step
/// (see [CR 510.2]): "all combat damage that's been assigned is dealt simultaneously." So they
/// see the step's totals, after it, in [`match_combat_dealt`].
///
/// [CR 510.2]: https://yawgatog.com/resources/magic-rules/#R5102
#[cold]
#[inline(never)]
pub(super) fn dealt_damage<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &Event<L>,
) -> Result<(), Full> {
    let Some(matched) = e.as_dealt_damage() else {
        return Ok(());
    };
    let MatchedEvent::DealtDamage { combat, .. } = matched else {
        return Ok(());
    };
    visit_kind(s, t, EventKind::DealtDamage, |s, trigger, of, words| {
        match taker(trigger.event) {
            Some(DamageTaker::PlayerBySource) => {}
            Some(DamageTaker::Permanent | DamageTaker::Player) if !combat => {}
            Some(DamageTaker::Permanent | DamageTaker::Player) | None => return Ok(()),
        }
        fire_through(s, t, trigger, of, &matched, words)
    })
}

/// One recipient of a step's combat damage, with the damage dealt to it after prevention and
/// replacement and the first source that dealt it. `to` is `None` only in the default a fixed
/// queue fills with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct CombatTotal<L: Layout = Small> {
    to: Option<Recipient<L>>,
    source: ObjectRef<L>,
    amount: L::Count,
}

/// The recipients of a step's combat damage, each once, in the order first dealt. Combat
/// assigns at most 128 parts of damage, so it holds every recipient.
pub(crate) type CombatTotals<L> = <L as Layout>::Queue<CombatTotal<L>, 128>;

/// Adds the combat damage `source` dealt to `to` to the step's totals ([`CombatTotals`]).
/// Damage that was all prevented was not dealt, and triggers nothing ([CR 603.2g]): "An event
/// that's prevented or replaced won't trigger anything."
///
/// [CR 603.2g]: https://yawgatog.com/resources/magic-rules/#R6032g
#[cold]
#[inline(never)]
pub(crate) fn add_combat_dealt<L: Layout>(
    totals: &mut CombatTotals<L>,
    source: ObjectRef<L>,
    to: Recipient<L>,
    amount: L::Count,
) -> Result<(), Full> {
    if amount.is_zero() {
        return Ok(());
    }
    if let Some(total) = totals
        .as_mut_slice()
        .iter_mut()
        .find(|total| total.to == Some(to))
    {
        total.amount = total.amount.checked_add(amount).ok_or_else(Full::here)?;
        return Ok(());
    }
    totals.push(CombatTotal {
        to: Some(to),
        source,
        amount,
    })
}

/// After a step's combat damage is dealt, offers each recipient's total to the triggers that
/// count each recipient once ([`DamageTaker::Permanent`], [`DamageTaker::Player`]): a creature
/// blocked by two creatures is dealt their damage at once and triggers once, for the total
/// (see CR 510.2). A creature dealt lethal damage still triggers, since state-based actions are
/// checked only after (see CR 704.3). A first-strike step and the regular step that follows
/// are two steps, and each triggers.
#[cold]
#[inline(never)]
pub(crate) fn match_combat_dealt<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    totals: &CombatTotals<L>,
) -> Result<(), Full> {
    for total in totals.iter() {
        let Some(to) = total.to else { continue };
        let matched = MatchedEvent::DealtDamage {
            source: total.source,
            to,
            amount: total.amount,
            combat: true,
        };
        visit_kind(
            s,
            t,
            EventKind::DealtDamage,
            |s, trigger, of, words| match taker(trigger.event) {
                Some(DamageTaker::Permanent | DamageTaker::Player) => {
                    fire_through(s, t, trigger, of, &matched, words)
                }
                Some(DamageTaker::PlayerBySource) | None => Ok(()),
            },
        )?;
    }
    Ok(())
}
