//! Triggered abilities: matching events and state, and putting waiting triggers on the
//! stack in APNAP order (architecture §8.3).
//!
//! Implements: CR 107.3m, CR 603.2, CR 603.3, CR 603.4, CR 603.6a, CR 603.8, CR 603.10

use vellum_kernel::stacks::{TokenMultiplicity as _, TriggerBatch as _};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::card::{Ability, AbilityIx, CastingKind, FaceIx, Trigger, Words};
use crate::continuous::layers;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Event, EventKind, Listens, MatchedEvent};
use crate::state::TriggeredAbility;
use crate::state::{
    AbilityController, AbilityRef, PendingTrigger, State, TriggerInfo, Zone, ZoneKey,
};
use crate::table::{Capability, GameTable};

mod attack;
mod blocked;
mod cast_number;
mod counters;
pub(crate) mod damage;
mod delayed;
mod draw;
mod exploits;
mod fires;
mod graveyard;
mod look_back;
mod other_zones;
mod secondary;
mod state;
mod step;
mod subject;
mod times;
mod waiting;
mod zone_batch;

pub(crate) use counters::{Placement, match_apart, match_batched_counters};
pub(crate) use exploits::exploited;
use fires::fires;
pub(crate) use look_back::match_look_back;
use look_back::{keep_last_known, look_back, look_back_kinds};
pub(crate) use secondary::life_lost;
pub(crate) use state::match_states;
pub(super) use step::begins;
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
            // The command zone keeps its own set, not one for each owner.
            Zone::Command => s.in_zone(Zone::Command),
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
        // A tap, an untap, a life gain or counters put, which few games listen for.
        if t.listens_anywhere().intersects(Listens::SECONDARY) {
            secondary::secondary(s, t, e)?;
        }
        return Ok(());
    };
    let k = matched.kind();
    let heard = t.listens_anywhere();
    if heard.hears(k) {
        match_kind(s, t, &matched)?;
    }
    // One test for the events also matched as another kind, which few games listen for.
    if heard.intersects(ALSO_MATCHED) {
        match_also(s, t, e, k, heard)?;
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

/// The kinds an event is also matched as, besides its own: a card put into a graveyard, for
/// a discard, damage seen from its recipient, for damage, a spell cast or copied, for a
/// cast, and an entry, for a transform.
const ALSO_MATCHED: Listens = Listens::event(EventKind::PutIntoGraveyard)
    .union(Listens::event(EventKind::DealtDamage))
    .union(Listens::event(EventKind::SpellCopied))
    .union(Listens::event(EventKind::Transformed));

/// [`match_event`] for an event that is also of another kind: out of line, since only a game
/// with an ability that triggers on a card put into a graveyard, on being dealt damage or on a
/// spell cast or copied looks.
#[cold]
#[inline(never)]
fn match_also<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &Event<L>,
    k: EventKind,
    heard: Listens,
) -> Result<(), Full> {
    // A card discarded into a graveyard is put into it too (see CR 701.9a): "To discard a
    // card, move it from its owner's hand to that player's graveyard."
    if heard.hears(EventKind::PutIntoGraveyard)
        && k == EventKind::Discard
        && let Some(put_into) = e.as_put_into_graveyard()
    {
        match_kind(s, t, &put_into)?;
    }
    // A damage event is also the recipient's: "whenever this creature is dealt damage".
    if heard.hears(EventKind::DealtDamage) && k == EventKind::Damage {
        damage::dealt_damage(s, t, e)?;
    }
    // A spell cast is also a spell cast or copied: "whenever you cast or copy".
    if heard.hears(EventKind::SpellCopied)
        && k == EventKind::Cast
        && let Some(cast_or_copy) = e.as_cast_or_copy()
    {
        match_kind(s, t, &cast_or_copy)?;
    }
    // A transform is also matched against the "enters or transforms into" abilities, which
    // are indexed under entries (see CR 701.27a).
    if heard.hears(EventKind::Transformed)
        && k == EventKind::Transformed
        && let Some(transformed) = e.matched()
    {
        visit_kind(s, t, EventKind::Enters, |s, trigger, of, words| {
            fire_through(s, t, trigger, of, &transformed, words)
        })?;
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
pub(super) fn fire_through<L: Layout>(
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
            // "This ability triggers only once each turn": once it has triggered this turn, no
            // later event and no further occurrence in this one triggers it.
            let once = t.can(Capability::AbilityUsedThisTurn) && a.is_once_each_turn();
            if L::Batch::SUPPORTED && t.batches() {
                let Some(batch) = times::batch(s, trigger, of.source, e) else {
                    return Ok(());
                };
                if once && !fires::first_this_turn(s, &of)? {
                    return Ok(());
                }
                pending.batch = batch;
                if let Some(words) = words {
                    pending.words = Some(s.capture_ability_words(words)?);
                }
                let merge_alike = !super::batch::ability_mutates_self(a);
                s.queue_trigger_coalescing(pending, merge_alike)?;
            } else {
                let mut times = times(s, trigger, e);
                if once && times != 0 {
                    times = u8::from(fires::first_this_turn(s, &of)?);
                }
                if let Some(words) = words
                    && times != 0
                {
                    pending.words = Some(s.capture_ability_words(words)?);
                }
                for _ in 0..times {
                    queue(s, t, pending)?;
                }
            }
        }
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
    queue(s, t, pending)
}

/// Queues a triggered ability waiting for the stack (see CR 603.3). In a game whose table has no
/// batches ([`GameTable::without_batches`]), each trigger waits apart even where the layout could
/// merge identical ones, so that the game asks the same questions in both layouts.
#[inline]
pub(crate) fn queue<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    pending: PendingTrigger<L>,
) -> Result<(), Full> {
    if L::Batch::SUPPORTED && !t.batches() {
        return s.queue_trigger_apart(pending);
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
