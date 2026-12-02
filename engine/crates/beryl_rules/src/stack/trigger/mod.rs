//! Triggered abilities: matching events and state, and putting waiting triggers on the
//! stack in APNAP order (architecture §8.3).
//!
//! Implements: CR 107.3m, CR 603.2, CR 603.3, CR 603.4, CR 603.6a, CR 603.8, CR 603.10

use beryl_card::{CombatDamageRecipient, PlayerDesignation};
use beryl_kernel::Number as _;

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::card::{
    Ability, AbilityIx, CastingKind, CastingKinds, CastingOption, Castings, FaceIx, Subject,
    Trigger, TriggerEvent, Types, Words,
};
use crate::continuous::layers;
use crate::filter::is_for;
use crate::fixed::Full;
use crate::game::designations;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::query::Copiable;
use crate::replacement::event::{Event, EventKind, Listens, Reason, Recipient};
use crate::state::TriggeredAbility;
use crate::state::{
    AbilityController, AbilityRef, ObjectRef, PendingTrigger, State, TriggerInfo, Zone, ZoneKey,
};
use crate::table::{Capability, GameTable};

mod cast_number;
mod delayed;
mod draw;
mod other_zones;
mod state;
mod step;
mod subject;
mod times;
mod waiting;

pub(crate) use state::match_states;
pub(super) use step::begins;
use subject::MatchSubject;
use times::times;
pub(crate) use waiting::{next_to_stack, put_on_stack, same_trigger_again, waiting_or_on_stack};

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
pub(crate) fn match_event<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &Event<L>,
) -> Result<(), Full> {
    let Some(k) = e.kind() else {
        return Ok(());
    };
    let mask = Listens::event(k);
    if t.listens_anywhere().intersects(mask) {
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
                        fire(s, t, l.trigger, AbilityRef { ability, ..of }, e)?;
                    }
                }
            }
        }
        // The table counts the kinds that copy exceptions' triggered abilities and granted
        // triggered abilities listen to among those that work away from a face of the
        // battlefield's definitions. The granted ones are not among what the layer results say
        // the battlefield listens to, which the layers would pay for in every game.
        if t.listens_away().intersects(mask) {
            other_zones::match_away(s, t, k, e)?;
            if t.can(Capability::GivesTriggers) || t.can(Capability::Merges) {
                other_zones::match_given(s, t, k, e)?;
            }
            if t.listens_granted().intersects(mask) && !s.grant_rows().is_empty() {
                other_zones::match_granted(s, t, k, e)?;
            }
        }
        // Triggers wait in the order found, which the queue of them keeps: by seat.
        for player in s.players().in_seat_order() {
            for index in 0..s.player(player).emblems().len() {
                let card = s.player(player).emblems()[index];
                fire_sourceless(s, t, k, e, player, card)?;
            }
        }
        // The abilities of each designation a player holds, which its holder controls (see
        // CR 726.2): "These triggered abilities have no source and are controlled by the player
        // who was the monarch at the time the abilities triggered."
        if t.can(Capability::PlayerMarks) {
            for designation in PlayerDesignation::ALL {
                if let Some((holder, card)) = designations::held(s, t, designation) {
                    fire_sourceless(s, t, k, e, holder, card)?;
                }
            }
        }
    }
    // A delayed ability waits in the state for its event (see CR 603.7), which with none waiting
    // costs one length test.
    if !s.delayed().is_empty() {
        if let Event::StepBegins { step, active, .. } = *e {
            super::delayed_triggers::fire_step(s, t, step, active)?;
        } else {
            delayed::match_delayed(s, t, e)?;
        }
    }
    Ok(())
}

/// Fires the triggered abilities of the card `card` that no object has, an emblem's or a
/// designation's, on `e`, an event of kind `k`, with `controller` as their controller.
fn fire_sourceless<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    e: &Event<L>,
    controller: Seat,
    card: L::Card,
) -> Result<(), Full> {
    if !Copiable::<L>::of_card(card).may_listen(t).hears(k) {
        return Ok(());
    }
    for l in t.listeners(card, FaceIx::FRONT, k) {
        let of = AbilityRef {
            source: None,
            card,
            face: FaceIx::FRONT,
            ability: TriggeredAbility::own(l.ability),
            controller: controller.into(),
        };
        fire(s, t, l.trigger, of, e)?;
    }
    Ok(())
}

/// Records the ability `of`, whose trigger is `trigger`, each time it triggers on `e`
/// ([`fires`], [`times`]). Its source, if it has one, is the object the trigger reads as "this".
fn fire<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    trigger: &Trigger,
    of: AbilityRef<L, TriggeredAbility>,
    e: &Event<L>,
) -> Result<(), Full> {
    fire_through(s, t, trigger, of, e, None)
}

/// Matches and queues a trigger, using the word map of its grant when one is supplied.
fn fire_through<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    trigger: &Trigger,
    mut of: AbilityRef<L, TriggeredAbility>,
    e: &Event<L>,
    words: Option<Words>,
) -> Result<(), Full> {
    if let Some(info) = fires(s, t, trigger, &mut of, e, words)? {
        let mut pending = PendingTrigger {
            of,
            info,
            words: None,
        };
        let a = ability(t, &of);
        if crate::interpret::condition_holds_through(s, t, &pending, a, words) {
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
    Ok(())
}

/// Whether a trigger of a source controlled by `you` fires on `e`, an event of the kind it
/// listens to, and with what: the event's object if it is the trigger's subject, the
/// event's player if the trigger is for them, and an amount. A trigger of the spell being
/// cast also keeps its source's paid costs in `of`.
///
/// Each kind of event says what it is about, and the subject and the players are read the
/// same way for every one ([`MatchSubject`], [`is_for`]). The card table has refused
/// every trigger this would not match ([`beryl_kernel::listener::listens_to`]).
#[allow(clippy::too_many_lines)]
fn fires<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    trigger: &Trigger,
    of: &mut AbilityRef<L, TriggeredAbility>,
    e: &Event<L>,
    words: Option<Words>,
) -> Result<Option<TriggerInfo<L>>, Full> {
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
    Ok(match (trigger.event, e) {
        (TriggerEvent::ClassLevel(wanted), &Event::ClassLevel { object, level })
            if wanted == level && subject.matches(object, words) =>
        {
            Some(info(Some(object), you, level.into()))
        }
        // A land played (see CR 305.1), never one put onto the battlefield (see CR 305.4).
        (TriggerEvent::PlaysLand, &Event::ZoneChange { object, reason, .. }) => {
            let player = s.controller(object.slot);
            (reason == Reason::Play && whose(player) && subject.matches(object, words))
                .then(|| info(Some(object), player, L::Count::ZERO))
        }
        // The amount is the X its spell was cast with
        // ([CR 107.3m](https://yawgatog.com/resources/magic-rules/#R1073m)): "If an object's
        // enters-the-battlefield triggered ability ... refers to X, and the spell that became
        // that object as it resolved had a value of X chosen for any of its costs, the value
        // of X for that ability is the same as the value of X for that spell".
        (event, &Event::ZoneChange { object, .. })
            if entered(s, event, object) && subject.matches(object, words) =>
        {
            Some(info(Some(object), you, s.x_of(object.slot).into()))
        }
        (TriggerEvent::Attacks, Event::Attack { attackers, .. }) => {
            let subject = if matches!(trigger.subject, Subject::AttachedTo) {
                subject.attached_host()
            } else {
                this
            };
            subject
                .filter(|&slot| attackers.contains(slot))
                .map(|slot| info(Some(s.object_ref(slot)), you, L::Count::ZERO))
        }
        (TriggerEvent::Blocks, &Event::Block { blocker, .. })
            if subject.matches(blocker, words) =>
        {
            Some(info(Some(blocker), you, L::Count::ZERO))
        }
        (TriggerEvent::PlayerAttacks, &Event::Attack { player, attackers }) if whose(player) => {
            let attacking = subject.count(attackers, &words());
            if attacking > 0 {
                Some(info(
                    None,
                    player,
                    L::Count::try_from_i64(attacking.into()).ok_or(Full)?,
                ))
            } else {
                None
            }
        }
        (
            TriggerEvent::DealsCombatDamageToPlayer(_),
            &Event::Damage {
                source,
                to: Recipient::Player(player),
                amount,
                combat: true,
            },
        ) if whose(player) && subject.matches(source, words) => {
            Some(info(Some(source), player, amount))
        }
        (
            TriggerEvent::DealsCombatDamageToPlayer(CombatDamageRecipient::PlayerOrPlaneswalker),
            &Event::Damage {
                source,
                to: Recipient::Permanent(object),
                amount,
                combat: true,
            },
        ) => planeswalker_controller(s, object)
            .filter(|&player| whose(player) && subject.matches(source, words))
            .map(|player| info(Some(source), player, amount)),
        (TriggerEvent::DealsDamage, &Event::Damage { source, amount, .. })
            if subject.matches(source, words) =>
        {
            Some(info(Some(source), you, amount))
        }
        (
            TriggerEvent::Takes(wanted),
            &Event::DesignationTaken {
                player,
                designation,
            },
        ) if wanted == designation && whose(player) => Some(info(None, player, L::Count::ZERO)),
        (
            TriggerEvent::CombatDamageBatch,
            &Event::CombatDamageBatch {
                controller,
                player,
                sources,
            },
        ) if whose(player) => {
            let dealing = subject.count(sources, &words());
            if dealing > 0 {
                let count = L::Count::try_from_i64(dealing.into()).ok_or(Full)?;
                Some(info(None, controller, count))
            } else {
                None
            }
        }
        (TriggerEvent::TurnedFaceUp, &Event::TurnedFaceUp { object })
            if subject.matches(object, words) =>
        {
            Some(info(Some(object), you, L::Count::ZERO))
        }
        (event, &Event::StepBegins { step, active, .. })
            if begins(event, step, || s.current_step_is_first()) =>
        {
            // See CR 303.4b: "The object or player an Aura is attached to is called enchanted."
            let matches = if trigger.whose == beryl_card::Players::Enchanted {
                this.and_then(|slot| s.object(slot).enchanted_player()) == Some(active)
            } else {
                whose(active)
            };
            matches.then(|| info(None, active, L::Count::ZERO))
        }
        (TriggerEvent::CreatesTokens, &Event::TokensCreated { controller, tokens })
            if whose(controller) =>
        {
            let matching = subject.count(tokens, &words());
            if matching > 0 {
                Some(info(
                    None,
                    controller,
                    L::Count::try_from_i64(matching.into()).ok_or(Full)?,
                ))
            } else {
                None
            }
        }
        (
            event,
            &Event::Cast {
                spell,
                controller,
                costs,
                from,
                ..
            },
        ) if event.matches_cast_from(from) && whose(controller) => {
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
                Some(info(
                    Some(spell),
                    controller,
                    crate::casting::cast_before(s)?,
                ))
            } else {
                None
            }
        }
        (TriggerEvent::Discards, &Event::ZoneChange { object, .. }) => {
            let discarder = s.object(object.slot).owner();
            discarder
                .filter(|&discarder| whose(discarder) && subject.matches(object, words))
                .map(|discarder| info(Some(object), discarder, L::Count::ZERO))
        }
        (TriggerEvent::Draws(_), &Event::Draw { player, .. }) if whose(player) => {
            Some(info(None, player, L::Count::ZERO))
        }
        (
            event @ (TriggerEvent::BecomesTarget | TriggerEvent::BecomesTargetOfSpell),
            &Event::Targeted {
                object,
                controller,
                spell,
            },
        ) if whose(controller) && subject.matches(object, words) => {
            let subject = if matches!(event, TriggerEvent::BecomesTargetOfSpell) {
                let Some(spell) = spell else {
                    return Ok(None);
                };
                spell
            } else {
                object
            };
            Some(info(Some(subject), controller, L::Count::ZERO))
        }
        (TriggerEvent::Mutates, &Event::Mutated { object, controller })
            if whose(controller) && subject.matches(object, words) =>
        {
            Some(info(Some(object), controller, L::Count::ZERO))
        }
        _ => None,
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
    Some(
        costs
            .paid(face)
            .filter_map(CastingOption::kind)
            .fold(CastingKinds::NONE, CastingKinds::with),
    )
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

/// Whether an entering event, the move of `object` onto the battlefield, is what `event`
/// triggers on: "enters", or "enters untapped" if the permanent is untapped. Triggers are
/// matched as the move finishes, before anything else can tap or untap the permanent, so
/// whether it is tapped now is whether it entered tapped (CR 603.2).
fn entered<L: Layout>(s: &State<L>, event: TriggerEvent, object: ObjectRef<L>) -> bool {
    matches!(event, TriggerEvent::Enters)
        || matches!(event, TriggerEvent::EntersUntapped) && !s.object(object.slot).is_tapped()
}

/// Matches abilities that look back in time and keeps the last-known information of
/// departing permanents their effects read.
pub(crate) fn match_look_back<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone)> + Clone,
) -> Result<(), Full> {
    if !s.delayed().is_empty() {
        crate::stack::delayed_triggers::fire_on_leaving(s, t, leaving.clone())?;
    }
    if t.can_either(
        Capability::LooksBackOnLeaving,
        Capability::CopiesPermanentSource,
    ) {
        if t.can(Capability::LooksBackOnLeaving) {
            match_leaving_triggers(s, t, leaving.clone())?;
        }
        if t.can(Capability::CopiesPermanentSource) {
            keep_copy_sources(s, t, leaving)?;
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
    leaving: impl Iterator<Item = (L::Slot, Zone)> + Clone,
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
    for (left, to) in leaving {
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
            for kind in look_back_kinds(to).filter(|&kind| listens.hears(kind)) {
                for l in t.listeners(card, face, kind) {
                    // CR 603.10: the game looks back to whether the ability existed just
                    // before the event, as the permanent is now.
                    if s.has_ability(slot, l.ability) {
                        let ability = TriggeredAbility::own(l.ability);
                        look_back(
                            s,
                            t,
                            &l.trigger.subject,
                            AbilityRef { ability, ..of },
                            &words,
                            object,
                        )?;
                    }
                }
            }
        }
        if merges {
            other_zones::look_back_merged(s, t, left, to)?;
        }
        keep_last_known(s, object, waiting)?;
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

/// The kinds of event a permanent leaving the battlefield for `to` is part of, in the order
/// they are matched: it dies if it goes to a graveyard (see CR 700.4), and it leaves.
fn look_back_kinds(to: Zone) -> impl Iterator<Item = EventKind> {
    [
        (EventKind::Dies, to == Zone::Graveyard),
        (EventKind::Leaves, true),
    ]
    .into_iter()
    .filter_map(|(kind, happened)| happened.then_some(kind))
}

/// Records the ability `of`, which looks back in time, if `left`, a permanent about to leave
/// the battlefield, is its trigger's subject as it is now ([`MatchSubject`]; see CR 603.10a). `words`
/// are those of its source. The trigger carries the permanent and the player who controls it.
fn look_back<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    subject: &Subject,
    of: AbilityRef<L, TriggeredAbility>,
    words: &Words,
    left: ObjectRef<L>,
) -> Result<(), Full> {
    let subject = MatchSubject {
        state: s,
        table: t,
        subject,
        source: of.source.map(|source| source.slot),
        controller: of.controller.seat(),
    };
    if !subject.matches(left, || *words) {
        return Ok(());
    }
    let info = TriggerInfo::new(Some(left), s.controller(left.slot), L::Count::ZERO);
    enqueue(
        s,
        t,
        PendingTrigger {
            of,
            info,
            words: None,
        },
    )
}

/// Keeps the last-known information of `left`, a permanent about to leave the battlefield, if
/// some ability triggered on it: if more than the `waiting` triggers from before it now wait.
fn keep_last_known<L: Layout>(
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
