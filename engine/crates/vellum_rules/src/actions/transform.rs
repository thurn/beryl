//! Cards put onto the battlefield transformed
//! ([CR 712.11a](https://yawgatog.com/resources/magic-rules/#R71211a)).
//!
//! Implements: CR 701.27a, CR 701.27c, CR 701.27d, CR 701.27e, CR 701.27g, CR 712.11a, CR 712.11b

use vellum_card::{Objects, Players};

use crate::bitboard::Bitboard;
use crate::card::{FaceIx, Types};
use crate::continuous::layers;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Entry, EventKind, Reason};
use crate::state::{ObjectRef, State, Zone};
use crate::table::{Capability, GameTable};
use crate::zones;
use vellum_card::definition::Shape;
use vellum_kernel::reference::Permanent;

/// Turns a permanent to its other face ([CR 701.27a]): "To transform a permanent, turn
/// it over so that its other face is up." A single-faced card that copies a double-faced
/// card cannot transform ([CR 701.27d]): "If a spell or ability instructs a player to
/// transform a permanent that isn’t represented by a double-faced token or a double-faced
/// card, nothing happens." A face-down permanent cannot transform (see CR 712.12a).
///
/// [CR 701.27a]: https://yawgatog.com/resources/magic-rules/#R70127a
/// [CR 701.27d]: https://yawgatog.com/resources/magic-rules/#R70127d
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face a permanent would transform into (see CR 701.27e)"
)]
fn turned_face<L: Layout>(s: &State<L>, t: &GameTable, permanent: Permanent<L>) -> Option<FaceIx> {
    let slot = permanent.slot();
    let printed = t.def(s.card_really_is(slot));
    let visible = s.copiable(slot);
    if printed.shape != Shape::Transforming || visible.shape(t) != Shape::Transforming {
        return None;
    }
    let face = match s.object(slot).face() {
        FaceIx::FRONT => FaceIx::BACK,
        FaceIx::BACK => FaceIx::FRONT,
        _ => return None,
    };
    // CR 701.27e: "If a spell or ability instructs a player to transform a permanent,
    // and the face that permanent would transform into is an instant or sorcery face,
    // nothing happens." https://yawgatog.com/resources/magic-rules/#R70127e
    (!printed
        .face(face)
        .types
        .intersects(Types::INSTANT.union(Types::SORCERY)))
    .then_some(face)
}

/// The face an instruction to transform turns `permanent` to, if it transforms
/// ([`turned_face`]). A permanent with daybound or nightbound transforms only by those
/// abilities (see [CR 702.145b]): daybound means "This permanent can't transform except due to
/// its daybound ability," and nightbound the same of itself (see CR 702.145e).
///
/// [CR 702.145b]: https://yawgatog.com/resources/magic-rules/#R702145b
fn other_face<L: Layout>(game: &Game<'_, L>, permanent: Permanent<L>) -> Option<FaceIx> {
    let (s, t) = (&*game.state, game.table);
    if t.can(Capability::DayNight) {
        let (card, face) = s.definition(permanent.slot()).record(t);
        let facts = t.facts(card, face);
        if facts.daybound() || facts.nightbound() {
            return None;
        }
    }
    turned_face(s, t, permanent)
}

/// Transforms `permanent` by its daybound or nightbound ability (see CR 702.145c and see
/// CR 702.145f), if it can transform at all ([`turned_face`]). Whether it did. The caller
/// refreshes the layers and then raises the event ([`transformed`]).
pub(crate) fn bound_transform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
) -> bool {
    let Some(face) = turned_face(s, t, permanent) else {
        return false;
    };
    s.transform_permanent(t, permanent, face);
    true
}

/// Matches the event of the permanent in `slot` having transformed against the triggered
/// abilities that listen for it: "whenever this creature transforms into", and "enters or
/// transforms into" (see CR 701.27a). Called after every transform, once the layers are
/// refreshed. A game none of whose cards listens for it builds no event, at the cost of one AND.
#[inline]
pub(crate) fn transformed<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Result<(), Full> {
    if t.listens_anywhere().hears(EventKind::Transformed) {
        raise_transformed(s, t, slot)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn raise_transformed<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Result<(), Full> {
    let object = s.object_ref(slot);
    crate::stack::trigger::match_event(s, t, &event::Event::Transformed { object })
}

/// Carries out a transform and refreshes the layers before the next instruction reads
/// characteristics. The affected object stays the same (CR 701.27c).
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let mut affected = Bitboard::EMPTY;
    let objects = run.scene().objects(objects);
    for &slot in run.in_game_order(objects)?.iter() {
        let (game, resolution) = run.resolving();
        let Some(permanent) = game.state.permanent_at(slot) else {
            continue;
        };
        let own_source = resolution.entry.source() == Some(permanent.into());
        // CR 701.27g: "In both cases, if the permanent has already transformed or
        // converted, an instruction to do either is ignored."
        // https://yawgatog.com/resources/magic-rules/#R70127g
        if own_source && resolution.entry.source_has_transformed() {
            continue;
        }
        if let Some(face) = other_face(game, permanent) {
            game.state.transform_permanent(game.table, permanent, face);
            if own_source {
                resolution.entry.mark_source_transformed();
            }
            affected.insert(slot);
        }
    }
    if !affected.is_empty() {
        let game = run.game();
        layers::refresh(game.state, game.table, game.sink)?;
        crate::game::designations::check_permanents(game.state, game.table, game.sink)?;
        let mut transformed_ones = game.state.permanents_in(affected);
        while let Some(permanent) = game.state.next_permanent(&mut transformed_ones) {
            transformed(game.state, game.table, permanent.slot())?;
        }
    }
    Ok(Outcome::acted_on(run.state(), affected))
}

/// Exiles a permanent, then returns it to the battlefield transformed under its owner's
/// control. It returns as a new object
/// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)) with its back face up
/// ([`return_transformed`]). If it already left the battlefield, it isn't exiled, so it
/// doesn't return.
pub fn exile_and_return_transformed<L: Layout>(
    game: &mut Game<'_, L>,
    permanent: Permanent<L>,
) -> Result<(), Full> {
    let Some(permanent) = game.state.permanent(permanent.into()) else {
        return Ok(());
    };
    zones::move_to(game, permanent.into(), Zone::Exile, Reason::Exile)?;
    let slot = permanent.slot();
    if game.state.object(slot).zone() != Zone::Exile {
        return Ok(());
    }
    // Exile is never shared, so the exiled card has an owner.
    let Some(owner) = game.state.object(slot).owner() else {
        return Ok(());
    };
    return_transformed(game, owner, game.state.object_ref(slot))
}

/// Returns a card to the battlefield transformed under its owner's control
/// ([CR 712.11a](https://yawgatog.com/resources/magic-rules/#R71211a)): "If a spell or
/// ability puts a double-faced card onto the battlefield 'transformed' or 'converted,' it
/// enters the battlefield with its back face up. If a player is instructed to put a card
/// that isn't a double-faced card onto the battlefield transformed or converted, that card
/// stays in its current zone." It returns as a new object, and one that has changed zones
/// since it was named does not move
/// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)). A card in a shared
/// graveyard has no owner, and `player`, who performs the instruction, takes it.
pub fn return_transformed<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    card: ObjectRef<L>,
) -> Result<(), Full> {
    return_with_controller(game, player, card, None)
}

/// Shares the transformed-entry checks between the owner and specified-controller
/// instructions. See [CR 110.2a]: "If an effect instructs a player to put an object onto the
/// battlefield, that object enters the battlefield under that player's control unless the
/// effect states otherwise."
///
/// [CR 110.2a]: https://yawgatog.com/resources/magic-rules/#R1102a
#[allow(
    clippy::disallowed_methods,
    reason = "reads the back face the card would enter with (see CR 712.11b)"
)]
fn return_with_controller<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    card: ObjectRef<L>,
    controller: Option<Seat>,
) -> Result<(), Full> {
    if !game.state.is_current(card) {
        return Ok(());
    }
    let values = game.state.copiable(card.slot);
    if !values.shape(game.table).is_double_faced() {
        return Ok(());
    }
    // CR 712.11b: "If a player is instructed to put a double-faced card onto the
    // battlefield with an instant or sorcery face up, that card stays in its current zone."
    // https://yawgatog.com/resources/magic-rules/#R71211b
    if values
        .turned(game.table, FaceIx::BACK)
        .face(game.table)
        .types
        .intersects(Types::INSTANT.union(Types::SORCERY))
    {
        return Ok(());
    }
    let controller = controller
        .or_else(|| game.state.object(card.slot).owner())
        .unwrap_or(player);
    let entry = Entry {
        controller: Some(controller),
        face: FaceIx::BACK,
        ..Entry::default()
    };
    let crafted = game.state.crafted_from(card.slot);
    let (slot, to) = (card.slot, Zone::Battlefield);
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    event::move_batch_by(
        s,
        t,
        sink,
        controller,
        Bitboard::single(slot),
        to,
        Reason::Effect,
        entry,
    )?;
    // See CR 702.167c: "An ability of a permanent may refer to the exiled cards used to craft
    // it." The materials stay exiled with the permanent the card returned as.
    if let Some(from) = crafted
        && s.object(slot).zone() == Zone::Battlefield
    {
        s.relink_exiled(from, s.object_ref(slot));
    }
    Ok(())
}

/// Returns each card transformed (CR 712.11a) in the order the game lists them. The outcome
/// is the permanents that entered. An effect that names a controller must name one player.
#[cold]
#[inline(never)]
pub(crate) fn return_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    cards: Objects,
    controller: Option<Players>,
) -> Result<Outcome<L>, Full> {
    let controller = match controller {
        Some(players) => match run.scene().players(players).sole() {
            Some(player) => Some(player),
            None => return Ok(Outcome::NOTHING),
        },
        None => None,
    };
    let cards = run.elsewhere_than(cards, Zone::Battlefield);
    let taker = run.taker();
    for &slot in run.in_game_order(cards)?.iter() {
        let card = run.state().object_ref(slot);
        return_with_controller(run.game(), taker, card, controller)?;
    }
    Ok(run.now_in(cards, Zone::Battlefield))
}
