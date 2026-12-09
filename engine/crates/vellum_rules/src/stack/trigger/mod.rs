//! Triggered abilities: matching events and state, and putting waiting triggers on the
//! stack in APNAP order (architecture §8.3).
//!
//! Implements: CR 107.3m, CR 603.2, CR 603.3, CR 603.4, CR 603.6a, CR 603.8, CR 603.10

use vellum_card::CombatDamageRecipient;
use vellum_kernel::listener::{
    AttackTrigger, CastTrigger, ClassifiedTrigger, DamageTrigger, EntersTrigger, TargetedTrigger,
};
use vellum_kernel::stacks::{TokenMultiplicity as _, TriggerBatch as _};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::card::{
    Ability, AbilityIx, CastingKind, CastingKinds, Castings, FaceIx, Subject, Trigger, Types, Words,
};
use crate::continuous::layers;
use crate::filter::is_for;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Event, EventKind, Listens, MatchedEvent, Reason, Recipient};
use crate::state::TriggeredAbility;
use crate::state::{
    AbilityController, AbilityRef, ObjectRef, PendingTrigger, State, TriggerInfo, Zone, ZoneKey,
};
use crate::table::{Capability, GameTable};

mod blocked;
mod cast_number;
mod delayed;
mod draw;
mod graveyard;
mod look_back;
mod other_zones;
mod state;
mod step;
mod subject;
mod times;
mod waiting;
mod zone_batch;

pub(crate) use look_back::match_look_back;
use look_back::{keep_last_known, look_back, look_back_kinds};
pub(crate) use state::match_states;
pub(super) use step::begins;
use subject::MatchSubject;
use times::times;
pub use waiting::next_to_stack;
pub use waiting::put_on_stack;
pub(crate) use waiting::{same_trigger_again, waiting_or_on_stack};
pub(crate) use zone_batch::match_batched_graveyard;

/// The triggered ability a waiting trigger or stack entry names: one of its face's own, or one
/// of its grants that a copy exception gives ([`Copiable::given_abilities`]).
#[inline]
#[allow(
    clippy::disallowed_methods,
    reason = "reads a triggered ability by the card and face its trigger recorded"
)]
pub(crate) fn ability<L: Layout>(
    t: &GameTable,
    of: &AbilityRef<L, TriggeredAbility>,
) -> &'static Ability {
    of.ability.of_face(t.def(of.card).face(of.face))
}

/// The triggered ability `ability` of the face `face` of `card`, as the permanent in `slot`
/// has it now. Its controller comes from the layer results (see [CR 110.2]):
/// "Every permanent has a controller."
///
/// [CR 110.2]: https://yawgatog.com/resources/magic-rules/#R1102
#[inline]
fn of_permanent<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    card: L::Card,
    face: FaceIx,
    ability: TriggeredAbility,
) -> AbilityRef<L, TriggeredAbility> {
    AbilityRef {
        source: Some(s.object_ref(slot)),
        card,
        face,
        ability,
        controller: s.derived(slot).controller.into(),
    }
}

/// The players who control the triggered abilities of the object in `slot`, outside the
/// battlefield, that work where it is ([`away`]): its controller or owner, or for an unclaimed
/// card in a shared graveyard or library, every player. Such a card has no owner and is
/// in each player's graveyard or library (the shared-deck format: "Anything referring to
/// 'your' graveyard or library is referencing the shared zone"), so its ability is matched
/// once for each player, with that player as its controller and its "you". The rule for a
/// card with no owner is the format's (see [CR 113.8]): "The controller of a triggered ability
/// on the stack ... is the player who controlled the ability's source when it triggered, or,
/// if it had no controller, the player who owned the ability's source when it triggered."
///
/// [CR 113.8]: https://yawgatog.com/resources/magic-rules/#R1138
#[inline]
pub(crate) fn away_controllers<L: Layout>(s: &State<L>, slot: L::Slot) -> PlayerSet {
    s.controller_or_owner(slot)
        .map_or_else(|| s.players(), PlayerSet::only)
}

/// The objects outside the battlefield with a triggered ability that works where they are: the
/// cards in a graveyard, in exile or on the stack whose card the game's table says has one for
/// that zone ([`GameTable::works_away`]). A game none of whose cards has such an ability reads
/// nothing ([`GameTable::zones_away`]), and a game with one reads the zones' membership, which the
/// zone move keeps, and the table, so the state keeps no set of its own.
///
/// see [CR 113.6b](https://yawgatog.com/resources/magic-rules/#R1136b): "An ability that states which
/// zones it functions in functions only from those zones."
pub(crate) fn away<L: Layout>(s: &State<L>, t: &GameTable) -> Bitboard<L::Slot> {
    let zones = t.zones_away();
    if zones.is_empty() {
        return Bitboard::EMPTY;
    }
    let mut candidates = Bitboard::EMPTY;
    for zone in zones.iter() {
        candidates |= match zone {
            Zone::Stack => s.zone(ZoneKey::Stack),
            zone @ (Zone::Library
            | Zone::Hand
            | Zone::Battlefield
            | Zone::Graveyard
            | Zone::Exile
            | Zone::Nowhere
            | Zone::Merged) => s
                .players()
                .in_seat_order()
                .fold(Bitboard::EMPTY, |all, p| all | s.zone(ZoneKey::Of(p, zone))),
        };
    }
    candidates.filter(|slot| {
        let (card, _) = s.definition(slot).record(t);
        t.works_away(card).contains(s.object(slot).zone())
    })
}

/// Matches an event against listeners on the battlefield, in other zones ([`away`]), and on
/// emblems (see [CR 114.4]: "Abilities of emblems function in the command zone"), then checks
/// the delayed triggers waiting for a step or for another event. For entries ([CR 603.6a]): "all permanents on the
/// battlefield (including the newcomers) are checked for any enters-the-battlefield triggers".
///
/// [`GameTable::listeners`] indexes triggers by event kind. With no listeners for that kind,
/// the whole check is an AND ([`GameTable::listens_any`]).
///
/// [CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032): "Whenever a game event or game
/// state matches a triggered ability's trigger event, that ability automatically triggers."
///
/// [CR 114.4]: https://yawgatog.com/resources/magic-rules/#R1144
/// [CR 603.6a]: https://yawgatog.com/resources/magic-rules/#R6036a
pub fn match_event<L: Layout>(s: &mut State<L>, t: &GameTable, e: &Event<L>) -> Result<(), Full> {
    let Some(matched) = e.matched() else {
        return Ok(());
    };
    let k = matched.kind();
    let heard = t.listens_anywhere();
    if heard.hears(k) {
        match_kind(s, t, &matched)?;
    }
    // A card discarded into a graveyard is put into it too (see CR 701.9a): "To discard a
    // card, move it from its owner's hand to that player's graveyard."
    if heard.hears(EventKind::PutIntoGraveyard) && k == EventKind::Discard {
        discarded_into_graveyard(s, t, e)?;
    }
    // A delayed ability waits in the state for its event (see CR 603.7), which with none waiting
    // costs one length test. None waits for a card put into a graveyard
    // (`vellum_kernel::listener::listens_to` refuses one).
    if !s.delayed().is_empty() && k != EventKind::PutIntoGraveyard {
        match_delayed_event(s, t, &matched)?;
    }
    Ok(())
}

/// Out of line: matches delayed triggers waiting in the state for `e`.
#[cold]
#[inline(never)]
fn match_delayed_event<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &MatchedEvent<L>,
) -> Result<(), Full> {
    if let &MatchedEvent::Step { step, active } = e {
        super::delayed_triggers::fire_step(s, t, step, active)
    } else {
        delayed::match_delayed(s, t, e)
    }
}

/// [`match_event`] for a discard, as the card put into a graveyard: out of line, since only a
/// game with an ability that triggers on a card put into a graveyard looks.
#[cold]
#[inline(never)]
fn discarded_into_graveyard<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &Event<L>,
) -> Result<(), Full> {
    if let Some(put_into) = e.as_put_into_graveyard() {
        match_kind(s, t, &put_into)?;
    }
    Ok(())
}

/// Matches `e` as an event of its [`MatchedEvent::kind`], which some ability of the game listens
/// to, against the listeners on the battlefield, in other zones, on emblems and on designations.
#[inline]
pub(super) fn match_kind<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &MatchedEvent<L>,
) -> Result<(), Full> {
    visit_kind(s, t, e.kind(), |s, trigger, of, words| {
        fire_through(s, t, trigger, of, e, words)
    })
}

/// Visits the listeners of one event kind, including distinct instances of a granted ability.
#[inline]
fn visit_kind<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    mut visit: impl FnMut(
        &mut State<L>,
        &Trigger,
        AbilityRef<L, TriggeredAbility>,
        Option<Words>,
    ) -> Result<(), Full>,
) -> Result<(), Full> {
    let mask = Listens::event(k);
    // Only permanents can have changed what listens while the layer results are stale.
    let listening = s.listening().map_or(t.listens_any(), |listening| {
        debug_assert_eq!(
            listening,
            layers::listening(s, t, s.layer_results()).0,
            "the battlefield's listeners, as the layer results found them"
        );
        listening
    });
    if listening.intersects(mask) {
        for i in 0..s.battlefield().len() {
            let slot = s.battlefield()[i];
            let what = s.definition(slot);
            if !what.may_listen(t).intersects(mask) {
                continue;
            }
            let (card, face) = what.record(t);
            let of = of_permanent(s, slot, card, face, TriggeredAbility::default());
            for l in t.listeners(card, face, k) {
                // see CR 613.1f: a permanent that lost the ability has no trigger to match.
                if s.has_ability(slot, l.ability) {
                    let ability = TriggeredAbility::own(l.ability);
                    visit(s, l.trigger, AbilityRef { ability, ..of }, None)?;
                }
            }
        }
    }
    // The table counts the kinds that copy exceptions' triggered abilities and granted
    // triggered abilities listen to among those that work away from a face of the
    // battlefield's definitions. The granted ones are not among what the layer results say
    // the battlefield listens to, which the layers would pay for in every game.
    if t.listens_away().intersects(mask) {
        other_zones::match_away(s, t, k, &mut visit)?;
        if t.can(Capability::GivesTriggers) || t.can(Capability::Merges) {
            other_zones::match_given(s, t, k, &mut visit)?;
        }
        if t.listens_granted().intersects(mask) && !s.grant_rows().is_empty() {
            other_zones::match_granted(s, t, k, &mut visit)?;
        }
    }
    // Triggers wait in the order found, which the queue of them keeps: by seat.
    for player in s.players().in_seat_order() {
        for index in 0..s.player(player).emblems().len() {
            let card = s.player(player).emblems()[index];
            other_zones::visit_sourceless(s, t, k, player, card, &mut visit)?;
        }
    }
    // The abilities of each designation a player holds, which its holder controls (see
    // CR 726.2): "These triggered abilities have no source and are controlled by the player
    // who was the monarch at the time the abilities triggered."
    if t.can(Capability::PlayerMarks) {
        other_zones::visit_designations(s, t, k, &mut visit)?;
    }
    Ok(())
}

/// Matches and queues the occurrences of a trigger for a single object or event.
/// A grant supplies its own word map.
fn fire_through<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    trigger: &Trigger,
    mut of: AbilityRef<L, TriggeredAbility>,
    e: &MatchedEvent<L>,
    words: Option<Words>,
) -> Result<(), Full> {
    if let Some(info) = fires(s, t, trigger, &mut of, e, words)? {
        let mut pending = PendingTrigger {
            of,
            info,
            words: None,
            batch: Default::default(),
        };
        if L::Multiplicity::SUPPORTED
            && let &MatchedEvent::Damage { source, amount, .. } = e
            && s.is_current(source)
        {
            let mult = s.multiplicity(source.slot);
            if mult > 1 {
                let total = amount.to_u64();
                let per_trigger = if total >= mult { total / mult } else { 1 };
                if let Some(per) = L::Count::try_from_u64(per_trigger) {
                    pending.info.amount = per;
                }
            }
        }
        let a = ability(t, &of);
        if crate::interpret::condition_holds_through(s, t, &pending, a, words) {
            if L::Batch::SUPPORTED {
                let Some(batch) = times::batch(s, trigger, of.source, e) else {
                    return Ok(());
                };
                pending.batch = batch;
                if let Some(words) = words {
                    pending.words = Some(s.capture_ability_words(words)?);
                }
                let merge_alike = !super::batch::ability_mutates_self(a);
                s.queue_trigger_coalescing(pending, merge_alike)?;
            } else {
                let times = times(s, trigger, e);
                if let Some(words) = words
                    && times != 0
                {
                    pending.words = Some(s.capture_ability_words(words)?);
                }
                for _ in 0..times {
                    s.queue_trigger(pending)?;
                }
            }
        }
    }
    Ok(())
}

/// Whether a trigger of a source controlled by `you` fires on `e`, an event of the kind it
/// listens to, and with what: the event's object if it is the trigger's subject, the
/// event's player if the trigger is for them, and an amount. A trigger of the spell being
/// cast also keeps its source's paid costs in `of`.
///
/// Each kind of event says what it is about, and the subject and the players are read the
/// same way for every one ([`MatchSubject`], [`is_for`]). The card table has refused
/// every trigger this would not match ([`vellum_kernel::listener::listens_to`]).
#[allow(clippy::too_many_lines)]
fn fires<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    trigger: &Trigger,
    of: &mut AbilityRef<L, TriggeredAbility>,
    e: &MatchedEvent<L>,
    words: Option<Words>,
) -> Result<Option<TriggerInfo<L>>, Full> {
    let Ok(classified) = ClassifiedTrigger::classify(trigger.event) else {
        return Ok(None);
    };
    debug_assert_eq!(classified.kind(), e.kind());
    let this = of.source.map(|r| r.slot);
    let you = of.controller.seat();
    let info = |object: Option<ObjectRef<L>>, player: Seat, amount: L::Count| {
        TriggerInfo::new(object, player, amount)
    };
    let whose = |player: Seat| is_for(&trigger.whose, player, you);
    let words = || words.unwrap_or_else(|| this.map_or(Words::NONE, |slot| s.words_of(slot)));
    let subject = MatchSubject {
        state: s,
        table: t,
        subject: &trigger.subject,
        source: this,
        controller: you,
    };
    Ok(match *e {
        MatchedEvent::ClassLevel { object, level } => {
            let ClassifiedTrigger::ClassLevel(wanted) = classified else {
                return Ok(None);
            };
            (wanted == level && subject.matches(object, words))
                .then(|| info(Some(object), you, level.into()))
        }
        // The amount is the monstrosity's N, the X of the ability (see CR 701.37c).
        MatchedEvent::BecomesMonstrous { object, count } => {
            let ClassifiedTrigger::BecomesMonstrous = classified else {
                return Ok(None);
            };
            subject
                .matches(object, words)
                .then(|| info(Some(object), you, count))
        }
        MatchedEvent::Enters { object, reason, .. } => {
            let ClassifiedTrigger::Enters(kind) = classified else {
                return Ok(None);
            };
            match kind {
                // A land played (see CR 305.1), never one put onto the battlefield (see CR 305.4).
                EntersTrigger::PlaysLand => {
                    let player = s.controller(object.slot);
                    (reason == Reason::Play && whose(player) && subject.matches(object, words))
                        .then(|| info(Some(object), player, L::Count::ZERO))
                }
                // The amount is the X its spell was cast with
                // ([CR 107.3m](https://yawgatog.com/resources/magic-rules/#R1073m)): "If an object's
                // enters-the-battlefield triggered ability ... refers to X, and the spell that became
                // that object as it resolved had a value of X chosen for any of its costs, the value
                // of X for that ability is the same as the value of X for that spell".
                EntersTrigger::Enters => subject
                    .matches(object, words)
                    .then(|| info(Some(object), you, s.x_of(object.slot))),
                // Triggers are matched as the move finishes, before anything else can tap or untap
                // the permanent, so whether it is tapped now is whether it entered tapped (CR 603.2).
                EntersTrigger::EntersUntapped => (!s.object(object.slot).is_tapped()
                    && subject.matches(object, words))
                .then(|| info(Some(object), you, s.x_of(object.slot))),
            }
        }
        MatchedEvent::Attack { player, attackers } => {
            let ClassifiedTrigger::Attack(kind) = classified else {
                return Ok(None);
            };
            match kind {
                AttackTrigger::Attacks => {
                    let subject = if matches!(trigger.subject, Subject::AttachedTo) {
                        subject.attached_host()
                    } else {
                        this
                    };
                    // The player the creature attacks, or the controller of the planeswalker it attacks,
                    // is recorded now for `vellum_card::Players::DefendingPlayer`: see CR 508.5, by which
                    // that player stays "the player that creature was attacking before it was removed
                    // from combat".
                    subject
                        .filter(|&slot| attackers.contains(slot))
                        .map(|slot| {
                            let defending = s.defending_player(slot).unwrap_or(you);
                            info(Some(s.object_ref(slot)), defending, L::Count::ZERO)
                        })
                }
                AttackTrigger::PlayerAttacks if whose(player) => {
                    let attacking = subject.count(attackers, &words());
                    if attacking > 0 {
                        let count = i64::try_from(attacking)
                            .ok()
                            .and_then(L::Count::try_from_i64)
                            .ok_or(Full::here())?;
                        Some(info(None, player, count))
                    } else {
                        None
                    }
                }
                AttackTrigger::PlayerAttacks => None,
            }
        }
        MatchedEvent::Block { blocker } => {
            let ClassifiedTrigger::Block = classified else {
                return Ok(None);
            };
            subject
                .matches(blocker, words)
                .then(|| info(Some(blocker), you, L::Count::ZERO))
        }
        MatchedEvent::Damage {
            source,
            to,
            amount,
            combat,
        } => {
            let ClassifiedTrigger::Damage(kind) = classified else {
                return Ok(None);
            };
            match kind {
                DamageTrigger::DealsDamage => subject
                    .matches(source, words)
                    .then(|| info(Some(source), you, amount)),
                DamageTrigger::DealsCombatDamageToPlayer(recipient) if combat => match to {
                    Recipient::Player(player)
                        if whose(player) && subject.matches(source, words) =>
                    {
                        Some(info(Some(source), player, amount))
                    }
                    Recipient::Permanent(object)
                        if recipient == CombatDamageRecipient::PlayerOrPlaneswalker =>
                    {
                        planeswalker_controller(s, object)
                            .filter(|&player| whose(player) && subject.matches(source, words))
                            .map(|player| info(Some(source), player, amount))
                    }
                    Recipient::Player(_) | Recipient::Permanent(_) => None,
                },
                DamageTrigger::DealsCombatDamageToPlayer(_) => None,
            }
        }
        MatchedEvent::DesignationTaken {
            player,
            designation,
        } => {
            let ClassifiedTrigger::DesignationTaken(wanted) = classified else {
                return Ok(None);
            };
            (wanted == designation && whose(player)).then(|| info(None, player, L::Count::ZERO))
        }
        MatchedEvent::CombatDamageBatch {
            controller,
            player,
            sources,
        } => {
            let ClassifiedTrigger::CombatDamageBatch = classified else {
                return Ok(None);
            };
            if !whose(player) {
                return Ok(None);
            }
            let dealing = subject.count(sources, &words());
            if dealing > 0 {
                let count = i64::try_from(dealing)
                    .ok()
                    .and_then(L::Count::try_from_i64)
                    .ok_or(Full::here())?;
                Some(info(None, controller, count))
            } else {
                None
            }
        }
        MatchedEvent::TurnedFaceUp { object } => {
            let ClassifiedTrigger::TurnedFaceUp = classified else {
                return Ok(None);
            };
            subject
                .matches(object, words)
                .then(|| info(Some(object), you, L::Count::ZERO))
        }
        MatchedEvent::Step { step, active } => {
            let ClassifiedTrigger::Step(kind) = classified else {
                return Ok(None);
            };
            if !begins(kind, step, || s.current_step_is_first()) {
                return Ok(None);
            }
            // See CR 303.4b: "The object or player an Aura is attached to is called enchanted."
            let matches = if trigger.whose == vellum_card::Players::Enchanted {
                this.and_then(|slot| s.object(slot).enchanted_player()) == Some(active)
            } else {
                whose(active)
            };
            matches.then(|| info(None, active, L::Count::ZERO))
        }
        MatchedEvent::Tokens { controller, tokens } => {
            let ClassifiedTrigger::Tokens = classified else {
                return Ok(None);
            };
            if !whose(controller) {
                return Ok(None);
            }
            let matching = subject.count(tokens, &words());
            if matching > 0 {
                let count = i64::try_from(matching)
                    .ok()
                    .and_then(L::Count::try_from_i64)
                    .ok_or(Full::here())?;
                Some(info(None, controller, count))
            } else {
                None
            }
        }
        MatchedEvent::Cast {
            spell,
            controller,
            costs,
            from,
            replicates,
        } => {
            let ClassifiedTrigger::Cast(kind) = classified else {
                return Ok(None);
            };
            let from_matches = match kind {
                CastTrigger::Casts => true,
                CastTrigger::CastsFrom(origin) => origin == from,
            };
            if !from_matches || !whose(controller) {
                return Ok(None);
            }
            let matches = if t.can(Capability::ManaValueAmount) {
                subject.matches_cast(spell, words)?
            } else {
                subject.matches(spell, words)
            };
            if matches && cast_number::matches(s, controller, trigger.cast_number) {
                if of.source == Some(spell)
                    && let Some(paid) = paid_kinds(t, of, costs)
                {
                    of.controller = of.controller.with_cast_costs(paid);
                }
                let amount = if t.can_either(Capability::SpellsCast, Capability::Replicate) {
                    crate::casting::cast_amount(s, t, of, spell, replicates)?
                } else {
                    L::Count::ZERO
                };
                let info = info(Some(spell), controller, amount);
                Some(if !replicates.is_zero() && of.source == Some(spell) {
                    info.with_replicate_paid()
                } else {
                    info
                })
            } else {
                None
            }
        }
        MatchedEvent::Discard { object, .. } => {
            let ClassifiedTrigger::Discard = classified else {
                return Ok(None);
            };
            let discarder = s.object(object.slot).owner();
            discarder
                .filter(|&discarder| whose(discarder) && subject.matches(object, words))
                .map(|discarder| info(Some(object), discarder, L::Count::ZERO))
        }
        MatchedEvent::PutIntoGraveyard { object, from, .. } => {
            let ClassifiedTrigger::PutIntoGraveyard { from: wanted } = classified else {
                return Ok(None);
            };
            if trigger.batched || !wanted.is_none_or(|zone| zone == from) {
                return Ok(None);
            }
            graveyard::arrival(s, object, &trigger.whose, &subject, words)
        }
        MatchedEvent::LeavesGraveyard { object, .. } => {
            let ClassifiedTrigger::LeavesGraveyard = classified else {
                return Ok(None);
            };
            graveyard::owner(s, object, you, true)
                .filter(|&owner| {
                    whose(owner)
                        && !s.object(object.slot).is_token()
                        && subject.matches(object, words)
                })
                .map(|owner| info(Some(object), owner, L::Count::ZERO))
        }
        MatchedEvent::Draw { player, .. } => {
            let ClassifiedTrigger::Draw(_) = classified else {
                return Ok(None);
            };
            whose(player).then(|| info(None, player, L::Count::ZERO))
        }
        MatchedEvent::Targeted {
            object,
            controller,
            spell,
        } => {
            let ClassifiedTrigger::Targeted(kind) = classified else {
                return Ok(None);
            };
            if !whose(controller) || !subject.matches(object, words) {
                return Ok(None);
            }
            let target = match kind {
                TargetedTrigger::BecomesTarget => object,
                TargetedTrigger::BecomesTargetOfSpell => {
                    let Some(spell) = spell else {
                        return Ok(None);
                    };
                    spell
                }
            };
            Some(info(Some(target), controller, L::Count::ZERO))
        }
        MatchedEvent::Mutated { object, controller } => {
            let ClassifiedTrigger::Mutated = classified else {
                return Ok(None);
            };
            (whose(controller) && subject.matches(object, words))
                .then(|| info(Some(object), controller, L::Count::ZERO))
        }
        MatchedEvent::Blocked {
            attacker,
            blocker,
            first_for_attacker,
            first_for_blocker,
        } => {
            let ClassifiedTrigger::Blocked(kind) = classified else {
                return Ok(None);
            };
            let pair = blocked::Pair {
                attacker,
                blocker,
                first_for_attacker,
                first_for_blocker,
            };
            blocked::blocked(&subject, kind, pair, words)
        }
        MatchedEvent::CountersRemoved { object, kind, .. } => {
            let ClassifiedTrigger::CountersRemoved(wanted) = classified else {
                return Ok(None);
            };
            blocked::last_counter(&subject, wanted, object, kind, words)
        }
    })
}

/// Reads the source spell's paid costs for the intervening condition (see [CR 603.4]).
/// The trigger retains the costs in case the spell leaves the stack before the trigger
/// resolves (see [CR 608.2h]): "the effect uses the object's last known information."
///
/// [CR 603.4]: https://yawgatog.com/resources/magic-rules/#R6034
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
#[allow(
    clippy::disallowed_methods,
    reason = "reads the casting options printed on the face the source spell was cast as"
)]
fn paid_kinds<L: Layout>(
    t: &GameTable,
    of: &AbilityRef<L, TriggeredAbility>,
    costs: Castings,
) -> Option<CastingKinds> {
    let face = t.def(of.card).face(of.face);
    // With neither printed options nor a granted cost, no condition can read a paid cost.
    if face.casting.is_empty() && costs.is_empty() {
        return None;
    }
    Some(costs.kinds(face))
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

/// Records a triggered ability, if its intervening "if" holds now ([CR 603.4]): "When the trigger
/// event occurs, the ability checks whether the stated condition is true. The ability triggers only
/// if it is; otherwise it does nothing."
///
/// [CR 603.4]: https://yawgatog.com/resources/magic-rules/#R6034
pub(crate) fn enqueue<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    pending: PendingTrigger<L>,
) -> Result<(), Full> {
    if !crate::interpret::condition_holds(s, t, &pending, ability(t, &pending.of)) {
        return Ok(());
    }
    s.queue_trigger(pending)
}

/// Whether a cost of `kind` was paid for a permanent's spell, for an intervening "if" of its
/// enters ability (CR 603.4). The permanent remembers it from the moment it enters and never
/// otherwise while it stays; once it has left, the answer is what it was as the ability
/// triggered, and it triggered only if the cost was paid.
pub(crate) fn entered_with<L: Layout>(
    s: &State<L>,
    tr: &PendingTrigger<L>,
    kind: CastingKind,
) -> bool {
    match tr.of.source {
        Some(r) if s.is_current(r) => s.paid(r.slot, kind),
        _ => true,
    }
}
