//! Events and the pipeline every game action goes through (architecture §8.1, §8.2,
//! decision D10).
//!
//! A primitive performs its mutation through here: zone changes get replacement effects,
//! look-back trigger matching with last-known information, execution, a layer refresh, then
//! trigger matching and the sink; every other event is executed by its primitive and then
//! [`settle`]d the same way. The replacement effects are applied by [`replacement`].
//!
//! Implements: none. Coordinates replacement, mutation, and trigger matching for events.

pub use beryl_kernel::cause::{Cause, StackIx, Tag};
pub use beryl_kernel::event::{
    Event, EventKind, Impact, Listens, LossCause, MatchedEvent, Reason, Recipient, ReplacementKind,
    Replaces, Sink, Tagged, Work,
};

pub use crate::zones::tokens::TokenEntry;
use beryl_kernel::Attachment;
use beryl_kernel::mutate::Arrival;
use beryl_kernel::reference::{Exile, Permanent};
use beryl_kernel::stacks::TokenMultiplicity as _;

use crate::bitboard::Bitboard;
use crate::card::{CastingKinds, FaceIx, Subtype};
use crate::continuous::layers;
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue, Small};
use crate::replacement;
use crate::stack::trigger;
use crate::state::{AttackTarget, CounterKind, Memo, ObjectRef, State, Tracker, Zone};
use crate::table::{Capability, GameTable};
use crate::zone::Place;
use crate::zones::piles;

mod shared;

pub use shared::move_batch_by;
pub(crate) use shared::move_batch_to_by;
pub use shared::move_one_by;
use shared::{assert_none_taken, claim_taken, disown_unmoved, match_shared, putters};

/// How a permanent enters, as decided by whatever puts it onto the battlefield, before the
/// replacement effects of §8.2 apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Entry<L: Layout = Small> {
    pub tapped: bool,
    /// Put onto the battlefield attacking this player or planeswalker
    /// (see [CR 508.4](https://yawgatog.com/resources/magic-rules/#R5084)).
    pub attacking: Option<AttackTarget<L>>,
    /// Under this player's control rather than its owner's.
    pub controller: Option<Seat>,
    /// The face up.
    pub face: FaceIx,
    /// Counters it enters with ("enters with N time counters").
    pub counters: Option<(CounterKind, L::Count)>,
    /// The lore counters of a Saga's intrinsic entering replacement (one, unless a replacement
    /// of counters changed the number), which can be placed alongside other entry counters.
    pub saga_lore: L::Count,
    /// An entry replacement gives this permanent the prepared designation (see CR 723.3a).
    pub preparation: Preparation,
    /// Its controller chose to pay the life an "unless you pay N life" replacement asks.
    pub pay_life: bool,
    /// Its controller paid, before the move, the cost a replacement that lets it enter only
    /// if paid asks: a land being played pays before it moves ([`replacement::cost_to_enter`]).
    pub cost_paid: bool,
    /// What its spell was cast with that its abilities read, which it enters remembering
    /// ([`Memo`]): the kinds of cost paid, such as a kicker cost, and the value of X
    /// (see [CR 107.3m](https://yawgatog.com/resources/magic-rules/#R1073m)).
    pub paid: CastingKinds,
    pub x: L::Count,
    /// The object or player an Aura spell attaches to as it resolves (see CR 608.3c).
    pub attach: Option<Attachment<L::Slot>>,
}

/// The preparation designation an entry replacement can give an arriving permanent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Preparation {
    #[default]
    Unprepared,
    Prepared,
}

/// Gives the permanent that just entered what it enters with, has it remember what its
/// spell was cast with, and notes that it entered this turn, in a game with a card that reads
/// that.
pub(crate) fn arrive<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
    entry: Entry<L>,
) -> Result<(), Full> {
    let slot = permanent.slot();
    s.track(t, Tracker::EnteredThisTurn, permanent);
    s.arrive(
        permanent,
        Arrival {
            tapped: entry.tapped,
            attacking: entry.attacking,
            controller: entry.controller,
            face: entry.face,
            counters: entry.counters,
            attach: entry.attach,
        },
    )?;
    if entry.saga_lore > L::Count::default() {
        crate::saga::place_entry_lore(s, permanent, entry.saga_lore)?;
    }
    if !entry.paid.is_empty() {
        s.remember(slot, Memo::Paid(entry.paid))?;
    }
    // Only a nonzero X is remembered: a permanent with no memo of one answers 0.
    if !beryl_kernel::Number::is_zero(entry.x) {
        s.remember(slot, Memo::X(entry.x))?;
    }
    Ok(())
}

/// Starts the copy effect of the permanent that just arrived, if it chose to enter as a copy ([`Sink::copies`]), before the layers or any trigger look at it (see [CR 707.5]): "It
/// doesn't enter the battlefield, and then become a copy of that permanent. ... Also, any
/// enters-the-battlefield triggered abilities of the copy will have a chance to trigger."
///
/// [CR 707.5]: https://yawgatog.com/resources/magic-rules/#R7075
#[cold]
#[inline(never)]
fn start_copy<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    let slot = permanent.slot();
    let Some(i) = sink.copies.iter().position(|&(copier, _)| copier == slot) else {
        return Ok(());
    };
    let (_, values) = sink.copies.remove(i);
    s.enter_as_copy(permanent, values)
}

/// Has each permanent that chose a value as it entered remember it ([`Memo::Chosen`]), once
/// the batch has moved and before the layers or any trigger look at it, and empties the list
/// for the next batch.
#[cold]
#[inline(never)]
fn remember_chosen<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>) -> Result<(), Full> {
    let chosen = std::mem::take(&mut sink.chosen);
    for &(slot, value) in chosen.iter() {
        s.remember(slot, Memo::Chosen(value))?;
    }
    Ok(())
}

/// Executes the remaining steps of the pipeline for an event its primitive has executed:
/// a layer refresh so nothing reads `derived` dirty, trigger matching (§8.2, step 5), and
/// the sink.
pub fn settle<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    e: Event<L>,
) -> Result<(), Full> {
    layers::refresh(s, t, sink)?;
    trigger::match_event(s, t, &e)?;
    sink.push(e);
    Ok(())
}

/// Moves one object.
pub fn move_one<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    to: Zone,
    reason: Reason,
) -> Result<(), Full> {
    move_batch(
        s,
        t,
        sink,
        Bitboard::single(slot),
        to,
        reason,
        Entry::default(),
    )
}

/// Moves a set of objects to one zone simultaneously, through the whole pipeline (§8.2).
///
/// 1. Each move is proposed ([`replacement::Move`]), and replacement effects decide the object's
///    destination and how a permanent enters ([`replacement::moving`]). The events are those of
///    the moves as replaced, so a creature exiled instead of being put into a graveyard did
///    not die.
/// 2. Leaves-the-battlefield abilities look back in time
///    (see [CR 603.10a](https://yawgatog.com/resources/magic-rules/#R60310a)): they are matched
///    against the objects as they were, before any of the batch moves, with last-known
///    information captured for their bodies.
/// 3. The moves execute.
/// 4. Layers are recomputed, then enters abilities are matched against the objects as they
///    are on the battlefield, and discard abilities against each card discarded
///    (see [CR 603.6a](https://yawgatog.com/resources/magic-rules/#R6036a)): "Each time an event
///    puts one or more permanents onto the battlefield, all permanents on the battlefield
///    (including the newcomers) are checked for any enters-the-battlefield triggers that
///    match the event."
/// 5. Objects exiled "until" a permanent in the batch left the battlefield return, as one
///    more simultaneous batch (see [CR 610.3](https://yawgatog.com/resources/magic-rules/#R6103)):
///    "A second one-shot effect is created immediately after the specified event. This
///    second one-shot effect returns the object to its previous zone."
///
/// The events of all of it are kept as one group ([`Sink::push_joined`]): the batch is one
/// event, and no player can act between it and the return the rules make "immediately
/// after" it, which is told from it by its [`Reason::Return`].
pub fn move_batch<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    objects: Bitboard<L::Slot>,
    to: Zone,
    reason: Reason,
    entry: Entry<L>,
) -> Result<(), Full> {
    move_batch_to(s, t, sink, objects, to, Place::Top, reason, entry)
}

/// [`move_batch`] to a place in a library other than the top.
#[allow(clippy::too_many_arguments)]
pub(crate) fn move_batch_to<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    objects: Bitboard<L::Slot>,
    to: Zone,
    place: Place,
    reason: Reason,
    entry: Entry<L>,
) -> Result<(), Full> {
    move_batch_with_reasons::<L, false>(
        s,
        t,
        sink,
        objects,
        to,
        place,
        MoveReasons {
            ordinary: reason,
            sacrifices: None,
        },
        entry,
    )
}

/// The reason the objects in a batch move. A state-based action batch can also
/// sacrifice Sagas (see CR 704.5s), which move in the same batch (see CR 704.3).
#[derive(Clone, Copy)]
struct MoveReasons<'a, S: SlotId> {
    ordinary: Reason,
    sacrifices: Option<&'a Bitboard<S>>,
}

impl<S: SlotId> MoveReasons<'_, S> {
    #[inline]
    fn for_slot(self, slot: S) -> Reason {
        if self
            .sacrifices
            .is_some_and(|sacrifices| sacrifices.contains(slot))
        {
            Reason::Sacrifice
        } else {
            self.ordinary
        }
    }
}

/// Moves objects together while preserving each object's reason for moving. With `SHARED`, the
/// batch runs the shared-deck steps ([`shared`]); without, a debug build checks that it takes
/// no card from a shared zone, and a shared-deck game with a `PutIntoGraveyard` trigger enters
/// [`shared::untaken`] so cards entering the shared graveyard keep the player who put them
/// there while triggers match.
#[allow(clippy::too_many_arguments)]
fn move_batch_with_reasons<L: Layout, const SHARED: bool>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    objects: Bitboard<L::Slot>,
    to: Zone,
    place: Place,
    reasons: MoveReasons<'_, L::Slot>,
    entry: Entry<L>,
) -> Result<(), Full> {
    if !SHARED && s.shares_zones() && t.listens_anywhere().hears(EventKind::PutIntoGraveyard) {
        return shared::untaken(s, t, sink, objects, to, place, reasons, entry);
    }
    layers::refresh(s, t, sink)?;
    if !SHARED && cfg!(debug_assertions) {
        assert_none_taken(s, objects);
    }
    // Moving one object needs neither sorting nor scratch space for a full batch.
    if let Some(slot) = objects.sole() {
        return move_ordered::<L, 1, SHARED>(s, t, sink, &[slot], to, place, reasons, entry);
    }
    let ordered = s.in_game_order(t, objects)?;
    move_ordered::<L, 128, SHARED>(s, t, sink, ordered.as_slice(), to, place, reasons, entry)
}

/// Runs one simultaneous discard batch with its events in the supplied order. Random discard
/// supplies the order of its picks, which the session follows when scripting the flights.
#[cold]
#[inline(never)]
pub(crate) fn discard_in_order<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    ordered: &[L::Slot],
) -> Result<(), Full> {
    layers::refresh(s, t, sink)?;
    let reasons = MoveReasons {
        ordinary: Reason::RandomDiscard,
        sacrifices: None,
    };
    let (to, place, entry) = (Zone::Graveyard, Place::Top, Entry::default());
    if s.shares_zones() {
        let before = sink.taker.replace(player);
        let result = move_ordered::<L, 128, true>(s, t, sink, ordered, to, place, reasons, entry);
        sink.taker = before;
        return result;
    }
    move_ordered::<L, 128, false>(s, t, sink, ordered, to, place, reasons, entry)
}

/// Moves permanents simultaneously as state-based actions, preserving which were sacrificed.
#[cold]
#[inline(never)]
pub fn move_state_based<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    graveyard: Bitboard<L::Slot>,
    sacrifices: Bitboard<L::Slot>,
) -> Result<(), Full> {
    move_batch_with_reasons::<L, false>(
        s,
        t,
        sink,
        graveyard,
        Zone::Graveyard,
        Place::Top,
        MoveReasons {
            ordinary: Reason::StateBased,
            sacrifices: Some(&sacrifices),
        },
        Entry::default(),
    )
}

/// A prepared move: the slot, the old and new zones, and how it enters.
type PreparedMove<L> = (
    <L as Layout>::Slot,
    Zone,
    Zone,
    Entry<L>,
    <L as Layout>::Multiplicity,
);

/// Runs the zone-change pipeline for `ordered`, in the steps [`move_batch`] describes. With
/// `SHARED`, in a game whose players share a library and a graveyard, it first makes the
/// batch's taker the owner of each card it takes out of a shared zone, gives back the cards a
/// replacement effect kept there, and matches the triggers of each card put into a graveyard
/// with the player who put it there, read before the move ([`shared`]).
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the pipeline's steps in order, each a few lines, with the shared-deck format's"
)]
fn move_ordered<L: Layout, const N: usize, const SHARED: bool>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    ordered: &[L::Slot],
    to: Zone,
    place: Place,
    reasons: MoveReasons<'_, L::Slot>,
    entry: Entry<L>,
) -> Result<(), Full> {
    // Each move as replaced: the object, where it was, where it goes and how it enters. A
    // tuple rather than a `replacement::Move`: the queue is filled with defaults first, and
    // filling it with `replacement::Move`s cost the rollout benchmark 1% more instructions.
    let mut moves: L::Queue<PreparedMove<L>, N> = Default::default();
    let mut returning = Bitboard::EMPTY;
    if SHARED {
        claim_taken(s, sink, ordered, entry);
    }
    // Whether the game has an Aura, which may choose what it enchants as it enters and may be
    // attached to a card in a graveyard: a game with none asks neither below.
    let auras = t.subtypes().has(Subtype::Aura).possible();
    let mut prepare = |s: &mut State<L>, slot| {
        let proposal = replacement::Move {
            slot,
            from: s.object(slot).zone(),
            to,
            entry,
            cast: reasons.ordinary == Reason::Resolve,
        };
        let prepared = prepare_move(s, t, sink, proposal, auras)?;
        if prepared.is_some() && proposal.from == Zone::Battlefield {
            returning |= s.exiled_until(slot);
        }
        Ok(prepared)
    };
    if N > 1
        && to == Zone::Battlefield
        && entry.controller.is_none()
        && t.can(Capability::ChoosesAsEnters)
    {
        prepare_entries::<L, N>(s, ordered, &mut moves, prepare)?;
    } else {
        for &slot in ordered {
            if let Some(m) = prepare(s, slot)? {
                moves.push(m)?;
            }
        }
    }
    if SHARED {
        disown_unmoved(s, ordered, moves.as_slice());
    }
    // The permanents of the batch, each with where it goes. Read from the moves rather than
    // kept in a queue of their own, which every zone move would fill even in a game where
    // nothing looks back.
    let leaving = moves
        .iter()
        .filter(|&&(_, from, _, _, _)| from == Zone::Battlefield)
        .map(|&(slot, _, dest, _, _)| (slot, dest));
    // The cards of the batch leaving a graveyard, each with where it goes and why, which only a
    // game with an ability that triggers on one reads.
    let leaving_graveyards = moves
        .iter()
        .filter(|&&(_, from, _, _, _)| from == Zone::Graveyard)
        .map(|&(slot, _, dest, _, _)| (slot, dest, reasons.for_slot(slot)));
    trigger::match_look_back(s, t, leaving, leaving_graveyards)?;
    if t.can(Capability::Deathtouch) {
        for &(slot, _, _, _, _) in moves.iter() {
            s.record_deathtouch_source(t, slot)?;
        }
    }
    // The cards of merged or melded permanents going to a graveyard or library, which their
    // owners arrange once the batch has moved ([`piles`]): one AND while no permanent is made
    // of several cards, read before the moves end what the stores hold of them.
    let piles = leaving_piles(s, moves.as_slice());
    // A card that enters a shared graveyard has no owner after the move, so the player who
    // put it there is read now.
    let putters = SHARED.then(|| putters::<L, N>(s, moves.as_slice()));
    let changed =
        |slot, object, from, to, mult| zone_change(reasons, place, slot, object, from, to, mult);
    let first = moves.as_slice().as_ptr();
    // The permanents the batch puts onto the battlefield, in the order they move.
    let mut arrived: L::Queue<L::Slot, N> = Default::default();
    for each in moves.iter() {
        let &(slot, from, dest, entry, mult) = each;
        if dest == Zone::Battlefield && entry.pay_life {
            replacement::pay_life_to_enter(s, t, sink, slot, entry)?;
        }
        if auras && from == Zone::Graveyard {
            unattach_from(s, slot);
        }
        let down = (from == Zone::Stack && entry.face == FaceIx::DOWN).then(|| face_down(s, slot));
        s.move_object(sink, slot, dest, place)?;
        if dest == Zone::Battlefield {
            let permanent = s
                .permanent_at(slot)
                .expect("an object just moved onto the battlefield");
            arrive(s, t, permanent, entry)?;
            // See CR 702.37c: "When the spell resolves, it enters the battlefield with the
            // same characteristics the spell had." Its controller still pays its morph cost.
            if let Some(memos) = down {
                memos.remember(s, slot)?;
            }
            // A permanent spell that resolves becomes the permanent (see CR 608.3), and only
            // a copy of a spell, which is a token, was not cast (see CR 707.10).
            if from == Zone::Stack && t.can(Capability::RemembersCast) && !s.object(slot).is_token()
            {
                s.remember(slot, Memo::Cast)?;
            }
            if !sink.copies.is_empty() {
                start_copy(s, sink, permanent)?;
            }
            arrived.push_bounded(slot);
        }
        sink.push_joined(changed(slot, s.object_ref(slot), from, dest, mult), || {
            !std::ptr::eq(each, first)
        });
    }
    if !sink.chosen.is_empty() {
        remember_chosen(s, sink)?;
    }
    layers::refresh(s, t, sink)?;
    if arrived.len() > 1 {
        crate::continuous::arrival_timestamps::order(s, t, arrived.as_slice())?;
        layers::refresh(s, t, sink)?;
    }
    if !piles.is_empty() {
        piles::open(s, piles);
    }
    if t.can(Capability::Preparation) && !arrived.is_empty() {
        prepare_arrivals(s, t, sink, moves.as_slice())?;
    }
    match &putters {
        None => {
            for &(slot, from, dest, _, mult) in moves.iter() {
                trigger::match_event(s, t, &changed(slot, s.object_ref(slot), from, dest, mult))?;
            }
        }
        Some(putters) => {
            match_shared(s, t, moves.as_slice(), putters.as_slice(), reasons, place)?;
        }
    }
    if !arrived.is_empty() && t.can(Capability::Saga) {
        crate::saga::match_arrivals(s, t, arrived.as_slice())?;
    }
    if !returning.is_empty() {
        return_exiled(s, t, sink, returning)?;
    }
    Ok(())
}

/// The zone-change event of `object`, in `slot`, moving from `from` to `to` in a batch moved
/// for `reasons` to `place`.
#[inline]
fn zone_change<L: Layout>(
    reasons: MoveReasons<'_, L::Slot>,
    place: Place,
    slot: L::Slot,
    object: ObjectRef<L>,
    from: Zone,
    to: Zone,
    multiplicity: L::Multiplicity,
) -> Event<L> {
    Event::ZoneChange {
        object,
        from,
        to,
        reason: reasons.for_slot(slot),
        // see [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002): "Public zones
        // are zones in which all players can see the cards' faces" including the stack.
        // Keep the end chosen for a spell, even when the library was empty.
        library_top: match (from, to, place) {
            (Zone::Stack, Zone::Library, Place::Top) => Some(true),
            (Zone::Stack, Zone::Library, Place::Bottom) => Some(false),
            _ => None,
        },
        multiplicity,
    }
}

/// The cards of merged or melded permanents among `moves` going to a graveyard or library,
/// which their owners arrange once the batch has moved ([`piles`]): one AND while no permanent
/// is made of several cards.
#[inline]
fn leaving_piles<L: Layout>(s: &State<L>, moves: &[PreparedMove<L>]) -> Bitboard<L::Slot> {
    if !s.has_piles() {
        return Bitboard::EMPTY;
    }
    piles::leaving(
        s,
        moves
            .iter()
            .map(|&(slot, from, dest, _, _)| (slot, from, dest)),
    )
}

/// Returns objects exiled until a permanent leaves. See [CR 610.3c]: "An object returned
/// to the battlefield this way returns under its owner's control unless otherwise specified."
///
/// [CR 610.3c]: https://yawgatog.com/resources/magic-rules/#R6103c
#[cold]
#[inline(never)]
fn return_exiled<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    returning: Bitboard<L::Slot>,
) -> Result<(), Full> {
    sink.together_with_last();
    let result = move_batch(
        s,
        t,
        sink,
        returning,
        Zone::Battlefield,
        Reason::Return,
        Entry::default(),
    );
    sink.apart();
    result
}

/// Creates the prepare spell copies for permanents that entered prepared before any enters
/// trigger reads the completed batch (see CR 723.3c).
#[cold]
#[inline(never)]
fn prepare_arrivals<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    moves: &[PreparedMove<L>],
) -> Result<(), Full> {
    for &(slot, _, dest, entry, _) in moves {
        if dest == Zone::Battlefield
            && entry.preparation == Preparation::Prepared
            && let Some(permanent) = s.permanent_at(slot)
        {
            crate::objects::preparation::prepare(s, t, sink, permanent)?;
        }
    }
    Ok(())
}

/// Applies the replacements and attachment choices for one move before the batch moves.
/// For an Aura that enters without a specified attachment, "that player chooses what it will
/// enchant as the Aura enters the battlefield" (see [CR 303.4f]). If nothing is legal to enchant,
/// "the Aura remains in its current zone, unless that zone is the stack" (see [CR 303.4g]).
///
/// [CR 303.4f]: https://yawgatog.com/resources/magic-rules/#R3034f
/// [CR 303.4g]: https://yawgatog.com/resources/magic-rules/#R3034g
#[inline]
fn prepare_move<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    proposal: replacement::Move<L>,
    auras: bool,
) -> Result<Option<PreparedMove<L>>, Full> {
    let replacement::Move { slot, from, to, .. } = proposal;
    // see CR 111.8: "A token that has left the battlefield can't move to another zone or
    // come back onto the battlefield. If such a token would change zones, it remains in
    // its current zone instead." A token on the stack is a copy of a spell, which leaves
    // it as a spell does: onto the battlefield as a token as it resolves
    // (see [CR 608.3f](https://yawgatog.com/resources/magic-rules/#R6083f)), or to where a
    // card would go, where the state-based check ends it (see CR 704.5e). A copy of a card
    // never was on the battlefield, and only a cast of it moves it onto the stack
    // (see CR 707.12).
    if s.object(slot).is_token()
        && !matches!(from, Zone::Battlefield | Zone::Nowhere | Zone::Stack)
        && to != Zone::Stack
        && !(from == Zone::Exile && s.prepare_source(slot).is_some())
    {
        return Ok(None);
    }
    let mut m = replacement::moving(s, t, sink, proposal)?;
    if m.to == Zone::Battlefield && !m.entry.cost_paid && t.can(Capability::ChoosesAsEnters) {
        let Some(paid) = replacement::paying_to_enter(s, t, sink, m)? else {
            return Ok(None);
        };
        m = paid;
    }
    if auras && m.to == Zone::Battlefield && m.entry.attach.is_none() {
        match replacement::enchants(s, t, sink, slot, m.entry)? {
            replacement::Enchants::NotAnAura => {}
            replacement::Enchants::Host(Attachment::Object(host)) => {
                m.entry.attach = Some(Attachment::Object(crate::zones::tokens::stack::split_one(
                    s, host,
                )?));
            }
            replacement::Enchants::Host(host) => m.entry.attach = Some(host),
            replacement::Enchants::Nothing => {
                sink.copies.retain(|&(copier, _)| copier != slot);
                if from != Zone::Stack {
                    if let Some(card) = s.card_in(s.object_ref(slot), Exile) {
                        s.end_exiled_until(card);
                    }
                    return Ok(None);
                }
                m.to = Zone::Graveyard;
            }
        }
    }
    let mult = L::Multiplicity::of(s.multiplicity(m.slot)).unwrap_or(L::Multiplicity::ONE);
    Ok(Some((m.slot, m.from, m.to, m.entry, mult)))
}

/// When each permanent enters under its owner's control, prepare the moves by those players
/// in turn order (see [CR 101.4]): "the active player (the player whose turn it is) makes any
/// choices required, then the next player in turn order ... makes any choices required".
/// "Then the actions happen simultaneously." Keep the prepared moves in their original order
/// so committing the batch still reports the events in game order.
///
/// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
#[cold]
#[inline(never)]
fn prepare_entries<L: Layout, const N: usize>(
    s: &mut State<L>,
    ordered: &[L::Slot],
    moves: &mut L::Queue<PreparedMove<L>, N>,
    mut prepare: impl FnMut(&mut State<L>, L::Slot) -> Result<Option<PreparedMove<L>>, Full>,
) -> Result<(), Full> {
    let mut prepared: L::Queue<Option<PreparedMove<L>>, N> = Default::default();
    for _ in ordered {
        prepared.push(None)?;
    }
    for player in s.players_in_turn_order(s.players()) {
        for (&slot, result) in ordered.iter().zip(prepared.as_mut_slice()) {
            if s.object(slot).owner() == Some(player) {
                *result = prepare(s, slot)?;
            }
        }
    }
    for &m in prepared.iter().flatten() {
        moves.push(m)?;
    }
    Ok(())
}

/// Unattaches each Aura attached to the card in `slot`, which is leaving a graveyard, as
/// Animate Dead is attached while its enters ability waits. The object the card becomes is
/// new (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)), so the Aura is
/// attached to nothing, and goes to the graveyard as a state-based action (see CR 704.5m) unless
/// an instruction attaches it again.
#[cold]
#[inline(never)]
fn unattach_from<L: Layout>(s: &mut State<L>, slot: L::Slot) {
    for i in 0..s.battlefield().len() {
        let aura = s.battlefield()[i];
        if s.object(aura).attached_to() == Some(slot) {
            let aura = s.permanent_at(aura).expect("an Aura on the battlefield");
            s.unattach(aura);
        }
    }
}

/// Taps or untaps a permanent.
///
/// see [CR 701.26a](https://yawgatog.com/resources/magic-rules/#R70126a): "To tap a permanent,
/// turn it sideways from an upright position. Only untapped permanents can be tapped."
///
/// see [CR 701.26b](https://yawgatog.com/resources/magic-rules/#R70126b): "To untap a permanent,
/// rotate it back to the upright position from a sideways position. Only tapped permanents
/// can be untapped."
// Inline: every mana payment taps through here, and out of line it cost the rollout
// benchmark about a million instructions more than inlined into its callers.
#[inline]
pub(crate) fn set_tapped<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
    tapped: bool,
) -> Result<(), Full> {
    if s.object(permanent.slot()).is_tapped() == tapped {
        return Ok(());
    }
    if tapped {
        crate::objects::face_down::before_use(s, t, sink, permanent.slot())?;
    }
    let e = s.set_tapped(permanent, tapped);
    settle(s, t, sink, e)
}

/// Untaps a permanent, unless a stun counter comes off it instead (see CR 122.1d). Every
/// untap goes through here: the untap step's, and an effect's. Paying a cost taps through
/// [`set_tapped`] alone, so a game with no stun counters pays one capability test per untap.
#[inline]
pub(crate) fn untap<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    if t.can(Capability::Stun)
        && s.object(permanent.slot()).is_tapped()
        && crate::zones::counters::stun_instead_of_untap(s, t, sink, permanent)?
    {
        return Ok(());
    }
    set_tapped(s, t, sink, permanent, false)
}

/// What a face-down spell passes on to the permanent it becomes as it resolves, read before
/// it moves, which ends the spell's own memos.
#[derive(Clone, Copy)]
struct FaceDown {
    turns_up: bool,
}

/// [`FaceDown`] of the face-down spell in `slot`.
fn face_down<L: Layout>(s: &State<L>, slot: L::Slot) -> FaceDown {
    FaceDown {
        turns_up: s.turns_up_when_used(slot),
    }
}

impl FaceDown {
    /// Has the permanent in `slot` remember that it was a face-down spell, and that it is
    /// turned face up as it is used if the spell was.
    fn remember<L: Layout>(self, s: &mut State<L>, slot: L::Slot) -> Result<(), Full> {
        s.remember(slot, Memo::Morphed)?;
        if self.turns_up {
            s.remember(slot, Memo::TurnsUpWhenUsed)?;
        }
        Ok(())
    }
}
