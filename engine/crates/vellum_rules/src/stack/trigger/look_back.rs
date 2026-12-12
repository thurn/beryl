//! Triggered abilities that look back in time (see [CR 603.10a]): "Some zone-change triggers look
//! back in time. These are leaves-the-battlefield abilities, abilities that trigger when a player
//! sacrifices a permanent, abilities that trigger when a card leaves a graveyard". They are
//! matched before the objects of the event move.
//!
//! Implements: none. Matches triggers under the rules declared by its parent module.
//!
//! [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a

use vellum_kernel::Number as _;
use vellum_kernel::stacks::TriggerBatch as _;

use super::subject::MatchSubject;
use super::{ability, enqueue, of_permanent, other_zones};
use crate::card::{Ability, Trigger, TriggerEvent, Words};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::{EventKind, Listens, Reason};
use crate::state::{
    AbilityRef, ObjectRef, PendingTrigger, State, TriggerInfo, TriggeredAbility, Zone,
};
use crate::table::{Capability, GameTable};
use vellum_card::{Amount, Node, Objects, Players};

/// Matches abilities that look back in time and keeps the last-known information of
/// departing permanents their effects read.
///
/// `leaving_graveyards` are the cards of the batch that leave a graveyard, each with the zone it
/// goes to and why, read only in a game with an ability that triggers on one
/// ([`match_leaving_graveyards`]).
pub(crate) fn match_look_back<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone, Reason)> + Clone,
    leaving_graveyards: impl Iterator<Item = (L::Slot, Zone, Reason)>,
) -> Result<(), Full> {
    let to = |(slot, to, _): (L::Slot, Zone, Reason)| (slot, to);
    if !s.delayed().is_empty() {
        crate::stack::delayed_triggers::fire_on_leaving(s, t, leaving.clone().map(to))?;
    }
    if t.can_any([
        Capability::LooksBackOnLeaving,
        Capability::CopiesPermanentSource,
        Capability::ReadsTriggeringController,
        Capability::ReadsPaid,
        Capability::ReadsSaddled,
    ]) {
        if t.can(Capability::LooksBackOnLeaving) {
            match_leaving_triggers(s, t, leaving.clone())?;
            if t.can(Capability::BatchedZoneTriggers) {
                match_batched_leaving(s, t, &leaving)?;
            }
            if t.listens_anywhere().hears(EventKind::LeavesGraveyard) {
                match_leaving_graveyards(s, t, leaving_graveyards)?;
            }
        }
        if t.can(Capability::CopiesPermanentSource) {
            keep_copy_sources(s, t, leaving.clone().map(to))?;
        }
        if t.can(Capability::ReadsTriggeringController) {
            keep_triggering_objects(s, t, leaving.clone().map(to))?;
        }
        if t.can(Capability::ReadsPaid) {
            keep_paid_objects(s, leaving.clone().map(to))?;
        }
        if t.can(Capability::ReadsSaddled) {
            keep_saddled_sources(s, leaving.map(to))?;
        }
    }
    Ok(())
}

/// Matches the abilities that look back in time against the permanents of one event that are
/// about to leave the battlefield, each with the zone it goes to ([CR 603.10a]): "Some zone-change
/// triggers look back in time. These are leaves-the-battlefield abilities". For those
/// ([CR 603.10]), "the game “looks back in time” to determine if those abilities trigger, using
/// the existence of those abilities and the appearance of objects immediately prior to the
/// event." Every permanent of the event is still on the battlefield, so each permanent's
/// abilities are matched against each leaving one as it is now, the permanent's own and those of
/// the others leaving with it: two creatures that die together each see the other die.
///
/// Each leaving permanent that some ability triggered on keeps its last-known information
/// ([`State::record_last_known`]) for the abilities to read once it has left.
///
/// A permanent dies as it goes to a graveyard, whatever its types (see [CR 700.4]): "The term dies
/// means 'is put into a graveyard from the battlefield.'" A filter such as "a creature" is read
/// against the layer results, so a permanent that is no longer a creature does not die as one.
///
/// [CR 603.10a]: https://yawgatog.com/resources/magic-rules/#R60310a
/// [CR 603.10]: https://yawgatog.com/resources/magic-rules/#R60310
/// [CR 700.4]: https://yawgatog.com/resources/magic-rules/#R7004
fn match_leaving_triggers<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone, Reason)> + Clone,
) -> Result<(), Full> {
    let mask = Listens::LEAVING;
    if t.listens_away().intersects(mask) {
        other_zones::look_back_away(s, t, leaving.clone())?;
    }
    // In a game with mutate, a card under a merged permanent may listen where no permanent's
    // face does.
    let merges = t.can(Capability::Merges);
    if !t.listens_any().intersects(mask)
        || (!merges && !s.listening().unwrap_or(t.listens_any()).intersects(mask))
    {
        return Ok(());
    }
    for (left, to, reason) in leaving {
        let object = s.object_ref(left);
        let waiting = s.triggers().len();
        for i in 0..s.battlefield().len() {
            let slot = s.battlefield()[i];
            let what = s.definition(slot);
            let listens = what.may_listen(t);
            if !listens.intersects(mask) {
                continue;
            }
            let words = s.words_of(slot);
            let (card, face) = what.record(t);
            let of = of_permanent(s, slot, card, face, TriggeredAbility::default());
            for kind in look_back_kinds(to, reason).filter(|&kind| listens.hears(kind)) {
                for l in t.listeners(card, face, kind) {
                    // CR 603.10: the game looks back to whether the ability existed just
                    // before the event, as the permanent is now.
                    if !l.trigger.batched && s.has_ability(slot, l.ability) {
                        let ability = TriggeredAbility::own(l.ability);
                        look_back(
                            s,
                            t,
                            l.trigger,
                            AbilityRef { ability, ..of },
                            &words,
                            object,
                        )?;
                    }
                }
            }
        }
        if merges {
            other_zones::look_back_merged(s, t, left, to, reason)?;
        }
        keep_last_known(s, object, waiting)?;
    }
    Ok(())
}

/// Matches each "one or more" listener against the whole set of departing permanents
/// before any moves (see CR 603.10a). The set is one trigger occurrence (see [CR 603.2c]):
/// "An ability triggers only once each time its trigger event occurs."
///
/// [CR 603.2c]: https://yawgatog.com/resources/magic-rules/#R6032c
#[cold]
#[inline(never)]
fn match_batched_leaving<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: &(impl Iterator<Item = (L::Slot, Zone, Reason)> + Clone),
) -> Result<(), Full> {
    for kind in [EventKind::Dies, EventKind::Leaves, EventKind::Sacrificed] {
        if !t.listens_anywhere().hears(kind)
            || !leaving
                .clone()
                .any(|(_, to, reason)| look_back_kinds(to, reason).any(|happened| happened == kind))
        {
            continue;
        }
        super::visit_kind(s, t, kind, |s, trigger, of, words| {
            if !trigger.batched {
                return Ok(());
            }
            let controller = of.controller.seat();
            let source = of.source.map(|source| source.slot);
            for (slot, to, reason) in leaving.clone() {
                let subject = MatchSubject {
                    state: s,
                    table: t,
                    subject: &trigger.subject,
                    source,
                    controller,
                };
                let player = s.controller(slot);
                let object = s.object_ref(slot);
                if !look_back_kinds(to, reason).any(|happened| happened == kind)
                    || !crate::filter::is_for(&trigger.whose, player, controller)
                    || !subject.matches(object, || {
                        words.unwrap_or_else(|| source.map_or(Words::NONE, |slot| s.words_of(slot)))
                    })
                {
                    continue;
                }
                let info = TriggerInfo::new(Some(object), player, L::Count::ZERO);
                if super::zone_batch::queue_batched_zone_trigger(s, t, of, info, words)? {
                    if let Some(permanent) = s.permanent(object) {
                        s.record_last_known(permanent)?;
                    }
                    break;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Keeps the departing source of an ability that can make a token copy of it. The row is
/// taken after matching leaves triggers, while all permanents in the batch are still
/// present (see [CR 608.2h]): "the effect uses the object's last known information."
///
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
#[cold]
#[inline(never)]
fn keep_copy_sources<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone)>,
) -> Result<(), Full> {
    for (slot, _) in leaving {
        let Some(permanent) = s.permanent_at(slot) else {
            continue;
        };
        let source = Some(permanent.into());
        let waiting = s
            .triggers()
            .iter()
            .map(|pending| &pending.of)
            .chain(s.delayed().iter().map(|delayed| &delayed.of))
            .any(|of| of.source == source && ability(t, of).copies_permanent_source());
        if waiting
            || s.stack().iter().any(|entry| {
                entry.source() == source
                    && entry
                        .ability_in(t)
                        .is_some_and(Ability::copies_permanent_source)
            })
        {
            s.record_last_known(permanent)?;
        }
    }
    Ok(())
}

/// Keeps the last-known information of each departing permanent that a waiting trigger or an
/// ability on the stack triggered on, when that ability names the permanent's controller or
/// reads its power or toughness (see [CR 608.2h]): "if it's no longer in that zone ... the
/// effect uses the object's last known information." The monarch's "Whenever a creature deals
/// combat damage to the monarch, its controller becomes the monarch" (see [CR 726.2]) still
/// finds that controller after the creature dies before the ability resolves, and evolve still
/// compares the size of a creature that left (see CR 702.100a).
///
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
/// [CR 726.2]: https://yawgatog.com/resources/magic-rules/#R7262
#[cold]
#[inline(never)]
fn keep_triggering_objects<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone)>,
) -> Result<(), Full> {
    for (slot, _) in leaving {
        let Some(permanent) = s.permanent_at(slot) else {
            continue;
        };
        let object = Some(permanent.into());
        let waiting = s.triggers().iter().any(|pending| {
            pending.info.object == object && reads_triggering_object(ability(t, &pending.of))
        });
        if waiting
            || s.stack().iter().any(|entry| {
                entry.info().is_some_and(|info| info.object == object)
                    && entry.ability_in(t).is_some_and(reads_triggering_object)
            })
        {
            s.record_last_known(permanent)?;
        }
    }
    Ok(())
}

/// Keeps the last-known information of each departing permanent an ability on the stack
/// names as what its cost took (see [CR 608.2h]): "if it's no longer in that zone ... the effect
/// uses the object's last known information." Station's charge counters are still the tapped
/// creature's power after it dies in response.
///
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
#[cold]
#[inline(never)]
fn keep_paid_objects<L: Layout>(
    s: &mut State<L>,
    leaving: impl Iterator<Item = (L::Slot, Zone)>,
) -> Result<(), Full> {
    for (slot, _) in leaving {
        let Some(permanent) = s.permanent_at(slot) else {
            continue;
        };
        let object = Some(permanent.into());
        if s.stack().iter().any(|entry| entry.paid() == object) {
            s.record_last_known(permanent)?;
        }
    }
    Ok(())
}

/// Keeps the last-known information of each departing saddled permanent that is the source of
/// an ability waiting or on the stack, which asks whether it was saddled as it left. Caustic
/// Bronco's ruling: "If Caustic Bronco isn't on the battlefield as its triggered ability
/// resolves, use whether it was saddled or not before it left the battlefield". A permanent
/// that was not saddled needs no row: having none says so.
#[cold]
#[inline(never)]
fn keep_saddled_sources<L: Layout>(
    s: &mut State<L>,
    leaving: impl Iterator<Item = (L::Slot, Zone)>,
) -> Result<(), Full> {
    for (slot, _) in leaving {
        let Some(permanent) = s.permanent_at(slot) else {
            continue;
        };
        if !s
            .marks(slot)
            .contains(vellum_kernel::memos::ObjectMarks::SADDLED)
        {
            continue;
        }
        let source = Some(permanent.into());
        if s.stack().iter().any(|entry| entry.source() == source)
            || s.triggers()
                .iter()
                .any(|pending| pending.of.source == source)
        {
            s.record_last_known(permanent)?;
        }
    }
    Ok(())
}

/// Whether `ability` names the controller of the object it triggered on, or reads its power or
/// toughness.
fn reads_triggering_object(ability: &Ability) -> bool {
    let mut reads = false;
    ability.walk(&mut |node| {
        reads |= matches!(
            node,
            Node::Players(Players::ControllerOf(Objects::TriggeredOn))
                | Node::Amount(
                    Amount::Power(Objects::TriggeredOn) | Amount::Toughness(Objects::TriggeredOn)
                )
        );
    });
    reads
}

/// The kinds of event a permanent leaving the battlefield for `to` because of `reason` is part
/// of, in the order they are matched: it dies if it goes to a graveyard (see CR 700.4), it
/// leaves, and it is sacrificed if that is why it moves, wherever a replacement effect sends it
/// (see [CR 701.21a]): "To sacrifice a permanent, its controller moves it from the battlefield
/// directly to its owner's graveyard."
///
/// [CR 701.21a]: https://yawgatog.com/resources/magic-rules/#R70121a
pub(super) fn look_back_kinds(to: Zone, reason: Reason) -> impl Iterator<Item = EventKind> {
    [
        (EventKind::Dies, to == Zone::Graveyard),
        (EventKind::Leaves, true),
        (EventKind::Sacrificed, reason == Reason::Sacrifice),
    ]
    .into_iter()
    .filter_map(|(kind, happened)| happened.then_some(kind))
}

/// Records the ability `of`, which looks back in time, if `left`, a permanent about to leave
/// the battlefield, is its trigger's subject as it is now ([`MatchSubject`]; see CR 603.10a). `words`
/// are those of its source. The trigger carries the permanent and the player who controls it,
/// who for a sacrifice is the player who sacrificed it (see CR 701.21a), and whom a sacrifice
/// trigger's players must include. An exploit trigger, indexed with the sacrifice triggers, waits
/// for no zone change ([`super::exploited`]).
pub(super) fn look_back<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    trigger: &Trigger,
    mut of: AbilityRef<L, TriggeredAbility>,
    words: &Words,
    left: ObjectRef<L>,
) -> Result<(), Full> {
    // An exploit trigger is indexed under the sacrifice event too, but matches through
    // `super::exploited`; a sacrifice trigger hears only the players its `whose` names.
    let sacrificer_heard = trigger.event != TriggerEvent::Sacrifices
        || crate::filter::is_for(
            &trigger.whose,
            s.controller(left.slot),
            of.controller.seat(),
        );
    if trigger.event == TriggerEvent::Exploits || !sacrificer_heard {
        return Ok(());
    }
    let subject = MatchSubject {
        state: s,
        table: t,
        subject: &trigger.subject,
        source: of.source.map(|source| source.slot),
        controller: of.controller.seat(),
    };
    if !subject.matches(left, || *words) {
        return Ok(());
    }
    let batch = if L::Batch::SUPPORTED {
        let Some(batch) = super::times::look_back_batch(s, subject.subject, of.source, left) else {
            return Ok(());
        };
        batch
    } else {
        Default::default()
    };
    if of.source == Some(left) {
        of = with_departing_costs(s, t, of, left);
    }
    let info = TriggerInfo::new(Some(left), s.controller(left.slot), L::Count::ZERO);
    enqueue(
        s,
        t,
        PendingTrigger {
            of,
            info,
            words: None,
            batch,
        },
    )
}

/// `of`, an ability of `left` that triggers as it leaves the battlefield, carrying the costs
/// `left`'s spell was cast with, which it remembers until it moves: a condition such as blitz's
/// "When this permanent is put into a graveyard from the battlefield, draw a card", which it has
/// "as long as this permanent's blitz cost was paid" (see CR 702.152a), is asked of the
/// permanent as it last existed on the battlefield (see CR 603.10a). A face with no casting
/// option pays nothing to ask.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the casting options printed on the face the ability is of"
)]
fn with_departing_costs<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    of: AbilityRef<L, TriggeredAbility>,
    left: ObjectRef<L>,
) -> AbilityRef<L, TriggeredAbility> {
    if t.def(of.card).face(of.face).casting.is_empty() || of.controller.cast_costs().is_some() {
        return of;
    }
    let paid = s.memos(left.slot).iter().find_map(|memo| {
        if let vellum_kernel::memos::Memo::Paid(paid) = memo {
            Some(paid)
        } else {
            None
        }
    });
    paid.map_or(of, |paid| AbilityRef {
        controller: of.controller.with_cast_costs(paid),
        ..of
    })
}

/// Keeps the last-known information of `left`, a permanent about to leave the battlefield, if
/// some ability triggered on it: if more than the `waiting` triggers from before it now wait.
pub(super) fn keep_last_known<L: Layout>(
    s: &mut State<L>,
    left: ObjectRef<L>,
    waiting: usize,
) -> Result<(), Full> {
    if s.triggers().len() > waiting
        && let Some(permanent) = s.permanent(left)
    {
        s.record_last_known(permanent)?;
    }
    Ok(())
}

/// Matches the abilities that trigger when a card leaves a graveyard against each card of the
/// batch that does, before any of them moves (see CR 603.10a), so each is matched as it is in
/// the graveyard: a card that says "whenever a card leaves your graveyard" sees itself leave.
/// Each event is matched as any other is, on the battlefield, in the other zones, on emblems and
/// on designations ([`super::match_kind`]). Out of line: only a game with such an ability looks.
#[cold]
#[inline(never)]
fn match_leaving_graveyards<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone, Reason)>,
) -> Result<(), Full> {
    for (slot, _to, _reason) in leaving {
        let e = crate::replacement::event::MatchedEvent::LeavesGraveyard {
            object: s.object_ref(slot),
            multiplicity: Default::default(),
        };
        super::match_kind(s, t, &e)?;
    }
    Ok(())
}
