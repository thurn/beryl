//! Library ([CR 401](https://yawgatog.com/resources/magic-rules/#R401)).
//!
//! Implements: CR 401

use vellum_card::{
    Amount, Filter, LibraryOrder, LibraryPosition, LibraryRest, Objects, Players, Taken, prompt,
};

use crate::actions::reveal;
use crate::bitboard::Bitboard;
use crate::card::{Part, Prompt, Purpose, Stop};
use crate::casting;
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Entry, Event, Reason};
use crate::resolution::Resolution;
use crate::state::{ObjectRef, State, Zone, ZoneKey};
use crate::zone::Place;
use crate::zones;
use vellum_kernel::memos::LinkKind;
use vellum_kernel::reference::Library;

mod revealed;

/// The top `n` cards of a player's library, or all of it if it has fewer.
/// Uses the same card order as a draw ([`State::library_cards_from_top`]).
pub fn top<L: Layout>(s: &State<L>, player: Seat, n: u32) -> Bitboard<L::Slot> {
    s.library_cards_from_top(player)
        .take(usize::try_from(n).unwrap_or(usize::MAX))
        .collect()
}

/// Puts an object into its owner's library at `place`, from whatever zone it is in
/// ([CR 400.3](https://yawgatog.com/resources/magic-rules/#R4003)): "If an object would go to
/// any library, graveyard, or hand other than its owner's, it goes to its owner's
/// corresponding zone." A place under the top of a library with too few cards is its bottom
/// ([CR 401.7](https://yawgatog.com/resources/magic-rules/#R4017)): "If an effect causes a
/// player to put a card into a library 'Nth from the top,' and that library has fewer than N
/// cards in it, the player puts that card on the bottom of that library."
///
/// A spell leaves the stack without resolving, or is exiled instead
/// ([`crate::replacement::exiled_instead`]). A card already in the library moves within it and
/// stays the object it was, so whoever knew it still does.
pub fn put_into<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    object: ObjectRef<L>,
    place: Place,
) -> Result<(), Full> {
    if !game.state.is_current(object) {
        return Ok(());
    }
    match game.state.object(object.slot).zone() {
        Zone::Library => {
            if let Some(card) = game.state.card_in(object, Library) {
                game.state.reorder_library(card, place)?;
            }
            return Ok(());
        }
        Zone::Stack => {
            let Some(spell) = game.state.spell(object) else {
                return Ok(());
            };
            match casting::unstack(game.state, game.table, game.sink, spell, Zone::Library)? {
                Some(Zone::Library) => {}
                Some(to) => return zones::move_to(game, object, to, Reason::Effect),
                None => return Ok(()),
            }
        }
        Zone::Hand
        | Zone::Battlefield
        | Zone::Graveyard
        | Zone::Exile
        | Zone::Nowhere
        | Zone::Merged
        | Zone::Command => {}
    }
    let (cards, to) = (Bitboard::single(object.slot), Zone::Library);
    let (reason, entry) = (Reason::Effect, Entry::default());
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    event::move_batch_to_by(s, t, sink, player, cards, to, place, reason, entry)
}

/// Puts cards on the bottom of their owners' libraries in a random order. Their identities
/// are dealt anew among the slots they land in, so no player knows which is where
/// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "That library's owner
/// doesn't reveal the order in which the cards go into the library." The order comes from
/// the game's stream for everything but shuffles ([`crate::chance`]).
pub fn put_on_bottom_in_random_order<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let (to, place) = (Zone::Library, Place::Bottom);
    let (reason, entry) = (Reason::Effect, Entry::default());
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    event::move_batch_to_by(s, t, sink, player, cards, to, place, reason, entry)?;
    // Rebound within each owner's library, among the slots that went there. Each takes
    // from the one random stream, by seat. A shared library is rebound once.
    for owner in s.zone_owners(to).in_seat_order() {
        let mut moved: L::Queue<L::Slot, 64> = Default::default();
        for &slot in s.library(owner) {
            if cards.contains(slot) {
                moved.push(slot)?;
            }
        }
        s.rebind_at_random(moved.as_slice())?;
    }
    Ok(())
}

/// `player` puts `n` cards from their hand on top of their library in any order, or their
/// whole hand if it has fewer
/// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "If an effect puts two or
/// more cards in a specific position in a library at the same time, the owner of those cards
/// may arrange them in any order." One pick for each, each card going on top of the one
/// before, so the last picked is the top card: the first part of a split alone
/// ([`choices`]). The cards stay in the hand until the last is picked, then go to the
/// library at once, in the order picked. Returns the cards, in the library.
pub fn put_back<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    n: u32,
) -> Result<Bitboard<L::Slot>, Stop> {
    let hand = game.state.zone(ZoneKey::Of(player, Zone::Hand));
    let mut put = Bitboard::EMPTY;
    let mut order: L::Queue<L::Slot, 64> = Default::default();
    let limit = n.min(hand.count());
    for left in (1..=limit).rev() {
        if (hand & !put).is_empty() {
            break;
        }
        let put_back = Prompt::new(Purpose::PutBack)
            .most(u16::try_from(left).unwrap_or(u16::MAX))
            .places(prompt::Place::OnTop, prompt::Place::None)
            .part(Part::First);
        let card = choices::pick(game, resolution, player, hand & !put, put_back)?;
        put.insert(card);
        order.push(card)?;
    }
    move_hand_cards_in_order(game, put, order.as_slice(), Place::Top)?;
    Ok(put)
}

/// The first part of a split takes as many cards as the player chooses
/// (see [CR 608.2d]): "the player announces these while applying the effect."
/// All chosen cards move together, each going below the one picked before it
/// ([CR 401.4]): "the owner of those cards may arrange them in any order."
///
/// [CR 608.2d]: https://yawgatog.com/resources/magic-rules/#R6082d
/// [CR 401.4]: https://yawgatog.com/resources/magic-rules/#R4014
fn put_any_on_bottom<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
) -> Result<Bitboard<L::Slot>, Stop> {
    let mut left = game.state.zone(ZoneKey::Of(player, Zone::Hand));
    let prompt = Prompt::new(Purpose::PutBack)
        .places(prompt::Place::Bottom, prompt::Place::None)
        .part(Part::First);
    let mut put = Bitboard::EMPTY;
    let mut order: L::Queue<L::Slot, 64> = Default::default();
    while !left.is_empty() {
        let Some(slot) = choices::pick_or_end(game, resolution, player, left, prompt)? else {
            break;
        };
        left.remove(slot);
        put.insert(slot);
        order.push(slot)?;
    }
    if !put.is_empty() {
        move_hand_cards_in_order(game, put, order.as_slice(), Place::Bottom)?;
    }
    Ok(put)
}

/// Moves the cards in one event (see [`event::move_batch`]). The batch lands in game
/// order, then each arrived card goes above or below the ones picked before it
/// ([CR 401.4]): "That library's owner doesn't reveal the order in which the cards go into
/// the library."
///
/// [CR 401.4]: https://yawgatog.com/resources/magic-rules/#R4014
fn move_hand_cards_in_order<L: Layout>(
    game: &mut Game<'_, L>,
    cards: Bitboard<L::Slot>,
    order: &[L::Slot],
    place: Place,
) -> Result<(), Full> {
    event::move_batch_to(
        game.state,
        game.table,
        game.sink,
        cards,
        Zone::Library,
        place,
        Reason::Effect,
        Entry::default(),
    )?;
    let state = &mut *game.state;
    for &slot in order {
        if let Some(card) = state.card_in(state.object_ref(slot), Library) {
            state.reorder_library(card, place)?;
        }
    }
    Ok(())
}

/// `player` looks at the top `n` cards of their library, or all of it if it has fewer, takes
/// some into their hand as `take` says, puts `top_count` of them on top of their library in
/// any order, and puts the rest where `rest` names. Looking is an exception to
/// [CR 401.2](https://yawgatog.com/resources/magic-rules/#R4012): "Players can't look at or
/// change the order of cards in a library." With fewer cards, the player follows the
/// instructions in order for the cards that are there (see [CR 609.3]). Returns the cards
/// taken into hand.
///
/// What is asked, which saves and rollouts replay ([`choices`]):
///
/// - [`Taken::None`]: no hand picks.
/// - [`Taken::Put`] of `k`: with `k` or fewer cards looked at, they all go to the hand
///   unasked. Otherwise one pick for each; when `top_count == 0`, at the first part of an
///   arrangement whose count is the cards looked at, otherwise as a [`Purpose::Look`] pick.
///   The cards go to the hand together.
/// - [`Taken::MayReveal`]: a look whose count is `n` as it was told, opening with whether to
///   take a card and then which, among those the filter accepts for the player
///   ([`choices::may_pick`]). The card taken is revealed
///   (see [CR 701.20a](https://yawgatog.com/resources/magic-rules/#R70120a)): "To reveal a card,
///   show that card to all players for a brief time."
/// - [`Taken::MayTakeRevealed`]: reveal all the cards, then the same optional pick.
/// - [`Taken::OneOfEachType`]: reveal all the cards, then offer picks that can each count for
///   a different card type, with an end available from the first pick.
/// - [`Taken::ExileFaceDown`]: one [`Purpose::Look`] pick of the card to exile face down
///   ([`hide_one`]).
/// - `top_count > 0`: one pick for each card placed on top (from the top down), then all
///   chosen cards move to the top in that order ([CR 401.4]). With `top_optional`, each of
///   those picks opens with whether to put another card on top ([`choices::may_pick`]), and
///   the first "no" leaves the rest of the cards to `rest`.
/// - [`LibraryRest::Bottom`] with [`LibraryOrder::Any`]: one pick for each card of the rest at
///   the second part of the arrangement, whose count is the cards still to place, each going
///   under the ones before ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)):
///   "the owner of those cards may arrange them in any order."
/// - [`LibraryRest::Bottom`] with [`LibraryOrder::Random`]: nothing
///   ([`put_on_bottom_in_random_order`]).
/// - [`LibraryRest::Top`]: one pick for each card of the rest at the second part of an
///   arrangement, from the top down ([CR 401.4]).
/// - [`LibraryRest::Graveyard`]: put the remaining cards there together, without a pick.
/// - [`LibraryRest::Exile`]: exile the remaining cards together, face up, without a pick.
///
/// [CR 609.3]: https://yawgatog.com/resources/magic-rules/#R6093
#[allow(clippy::too_many_arguments)]
pub fn dig<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    n: u32,
    take: Taken,
    top_count: u8,
    top_optional: bool,
    rest: LibraryRest,
) -> Result<Bitboard<L::Slot>, Stop> {
    let looked = top(game.state, player, n);
    zones::look_at(game, player, looked);
    let rest_place = match rest {
        LibraryRest::Bottom(_) => prompt::Place::Bottom,
        LibraryRest::Top => prompt::Place::Top,
        LibraryRest::Graveyard => prompt::Place::Graveyard,
        LibraryRest::Exile => prompt::Place::Exile,
    };
    let arrange = Prompt::new(Purpose::Arrange).places(prompt::Place::Hand, rest_place);
    let cards = |cards: Bitboard<L::Slot>| u16::try_from(cards.count()).unwrap_or(u16::MAX);
    let mut taken = Bitboard::EMPTY;
    match take {
        Taken::None => {}
        Taken::PutIf { .. } => unreachable!("dig_instruction resolves the conditional count"),
        Taken::Put(k) => {
            if cards(looked) <= u16::from(k) {
                game.state.record_automatic_look(game.sink, player, looked);
                taken = looked;
            } else {
                let hand = if top_count == 0 {
                    arrange.part(Part::First)
                } else {
                    Prompt::new(Purpose::Look).places(prompt::Place::Hand, prompt::Place::None)
                };
                let hand = hand.count(cards(looked));
                for left in (1..=u16::from(k)).rev() {
                    let slot =
                        choices::pick(game, resolution, player, looked & !taken, hand.most(left))?;
                    taken.insert(slot);
                }
            }
            zones::move_all_by(game, player, taken, Zone::Hand, Reason::Effect)?;
        }
        Taken::MayReveal(filter) => {
            let count = cards(looked);
            taken = may_take_from_look(game, resolution, player, looked, count, filter, true)?;
        }
        Taken::MayTakeRevealed(filter) => {
            taken = revealed::take_one(game, resolution, player, looked, cards(looked), filter)?;
        }
        Taken::OneOfEachType => {
            taken = revealed::take_by_type(game, resolution, player, looked)?;
        }
        Taken::ExileFaceDown => hide_one(game, resolution, player, looked, rest_place)?,
    }
    // What is still in the library: not a card hidden in exile.
    let mut left = looked & !taken & game.state.in_zone(Zone::Library);
    if top_count > 0 && !left.is_empty() {
        if top_optional {
            up_to_on_top(game, resolution, player, &mut left, top_count, rest_place)?;
        } else if cards(left) <= u16::from(top_count) {
            let top_only =
                Prompt::new(Purpose::Arrange).places(prompt::Place::Top, prompt::Place::Top);
            order_on_top(game, resolution, player, &mut left, top_only, None)?;
        } else {
            let top_split = Prompt::new(Purpose::Arrange).places(prompt::Place::Top, rest_place);
            order_on_top(
                game,
                resolution,
                player,
                &mut left,
                top_split,
                Some(top_count),
            )?;
        }
    }
    match rest {
        LibraryRest::Bottom(LibraryOrder::Any) => {
            let bottom_arrange = if top_count > 0 {
                Prompt::new(Purpose::Arrange).places(prompt::Place::Top, prompt::Place::Bottom)
            } else {
                arrange
            };
            while !left.is_empty() {
                let bottom = bottom_arrange.count(cards(left)).part(Part::Second);
                let slot = choices::pick(game, resolution, player, left, bottom)?;
                put_into(game, player, game.state.object_ref(slot), Place::Bottom)?;
                left.remove(slot);
            }
        }
        LibraryRest::Bottom(LibraryOrder::Random) => {
            if !left.is_empty() {
                put_on_bottom_in_random_order(game, player, left)?;
            }
        }
        LibraryRest::Top => {
            let top_arrange = if matches!(take, Taken::None) {
                Prompt::new(Purpose::Arrange).places(prompt::Place::Top, prompt::Place::Top)
            } else {
                arrange
            };
            order_on_top(game, resolution, player, &mut left, top_arrange, None)?;
        }
        LibraryRest::Graveyard => {
            revealed::rest_to_graveyard(game, player, left)?;
        }
        LibraryRest::Exile => {
            revealed::rest_to_exile(game, player, left)?;
        }
    }
    Ok(taken)
}

/// Puts up to `most` of the cards of `left` on top of `player`'s library, as many as they
/// choose: each pick, from the top down, opens with whether to put another there
/// ([`choices::may_pick`]), and the first "no" ends the picks. The chosen cards then go on
/// top in that order
/// (see [CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "the owner of those
/// cards may arrange them in any order."
#[cold]
#[inline(never)]
fn up_to_on_top<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    left: &mut Bitboard<L::Slot>,
    most: u8,
    rest_place: prompt::Place,
) -> Result<(), Stop> {
    let mut order: L::Queue<L::Slot, 64> = Default::default();
    for rem in (1..=u16::from(most)).rev() {
        let count = u16::try_from(left.count()).unwrap_or(u16::MAX);
        let look = Prompt::new(Purpose::Look)
            .count(count)
            .most(rem)
            .places(prompt::Place::Top, rest_place);
        let Some(slot) = choices::may_pick(game, resolution, player, *left, look)? else {
            break;
        };
        left.remove(slot);
        order.push(slot)?;
    }
    for &slot in order.iter().rev() {
        put_into(game, player, game.state.object_ref(slot), Place::Top)?;
    }
    Ok(())
}

/// [`Taken::ExileFaceDown`]: `player` chooses one of the cards `looked` at and exiles it face
/// down, linked to the source of what is resolving, as hideaway says
/// (see [CR 702.75a](https://yawgatog.com/resources/magic-rules/#R70275a)): "Exile one of them face
/// down and put the rest on the bottom of your library in a random order." The player looked
/// at it, so they still know it in exile (see CR 406.3); no other player does. With no cards
/// looked at, nothing is exiled. A source that has left the battlefield since is a new object,
/// so the card is linked to nothing (see CR 607.2a). Out of line: only a game with hideaway
/// comes here.
#[cold]
#[inline(never)]
fn hide_one<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    looked: Bitboard<L::Slot>,
    rest_place: prompt::Place,
) -> Result<(), Stop> {
    if looked.is_empty() {
        return Ok(());
    }
    let count = u16::try_from(looked.count()).unwrap_or(u16::MAX);
    let pick = Prompt::new(Purpose::Look)
        .count(count)
        .most(1)
        .places(prompt::Place::Exile, rest_place);
    let slot = choices::pick(game, resolution, player, looked, pick)?;
    let card = Bitboard::single(slot);
    zones::exile_face_down_by(game, player, card, Reason::Effect)?;
    let exiled = card & game.state.in_zone(Zone::Exile);
    if let Some(source) = resolution.source() {
        crate::objects::linked::link(game, exiled, source, LinkKind::ExiledWith)?;
    }
    Ok(())
}

/// Takes an optional card accepted by the filter. Reveal the pick if the other players
/// have not already seen the entire set (see CR 701.20a).
fn may_take_from_look<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    looked: Bitboard<L::Slot>,
    count: u16,
    filter: Filter,
    reveal_picked: bool,
) -> Result<Bitboard<L::Slot>, Stop> {
    let words = resolution.words(game);
    let accepted = filter.select(game.state, game.table, looked, player, &words);
    let look = Prompt::new(Purpose::Look)
        .count(count)
        .most(1)
        .places(prompt::Place::Hand, prompt::Place::None);
    let picked = resolution.described_by(filter, |resolution| {
        choices::may_pick(game, resolution, player, accepted, look)
    })?;
    let Some(slot) = picked else {
        return Ok(Bitboard::EMPTY);
    };
    if reveal_picked {
        reveal::reveal(game, player, slot);
    }
    let card = game.state.object_ref(slot);
    zones::move_to_by(game, player, card, Zone::Hand, Reason::Effect)?;
    Ok(Bitboard::single(slot))
}

/// Picks `count` cards (or all of `left` when `count` is `None`) from `left` from the top
/// down and puts them on top of their owner's library in that order ([CR 401.4]).
pub(crate) fn order_on_top<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    left: &mut Bitboard<L::Slot>,
    prompt: Prompt,
    count: Option<u8>,
) -> Result<(), Stop> {
    let cards = |cards: Bitboard<L::Slot>| u16::try_from(cards.count()).unwrap_or(u16::MAX);
    let mut order: L::Queue<L::Slot, 64> = Default::default();
    match count {
        Some(n) => {
            for rem in (1..=u16::from(n)).rev() {
                let pick = prompt.count(cards(*left)).most(rem).part(Part::First);
                let slot = choices::pick(game, resolution, player, *left, pick)?;
                left.remove(slot);
                order.push(slot)?;
            }
        }
        None => {
            while !left.is_empty() {
                let pick = prompt.count(cards(*left)).part(Part::Second);
                let slot = choices::pick(game, resolution, player, *left, pick)?;
                left.remove(slot);
                order.push(slot)?;
            }
        }
    }
    for &slot in order.iter().rev() {
        put_into(game, player, game.state.object_ref(slot), Place::Top)?;
    }
    Ok(())
}

/// [`Effect::PutIntoLibrary`](vellum_card::Effect::PutIntoLibrary): "Put [objects] into their
/// owners' libraries [position]" (CR 400.3). The outcome is the cards that are there.
pub(crate) fn put_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    position: LibraryPosition,
) -> Result<Outcome<L>, Stop> {
    let place = match position {
        LibraryPosition::Top | LibraryPosition::FromTop(0 | 1) => Place::Top,
        LibraryPosition::Bottom => Place::Bottom,
        LibraryPosition::BottomRandom => {
            let cards = run.elsewhere_than(objects, Zone::Library);
            if !cards.is_empty() {
                run.remember(cards)?;
                let taker = run.taker();
                let game = run.game();
                let rest = crate::stack::unstack(game, cards, Zone::Library)?;
                put_on_bottom_in_random_order(game, taker, rest)?;
            }
            return Ok(run.now_in(cards, Zone::Library));
        }
        // CR 401.7: with "fewer than N cards in it, the player puts that card on the bottom
        // of that library."
        LibraryPosition::FromTop(n) => Place::UnderTop(n - 1),
        LibraryPosition::TopOrBottom => return put_at_owners_choice(run, objects),
        LibraryPosition::TopAnyOrder => return put_in_any_order(run, objects, Place::Top),
        LibraryPosition::BottomAnyOrder => return put_in_any_order(run, objects, Place::Bottom),
    };
    Ok(zones::put_instruction(run, objects, Zone::Library, place)?)
}

/// [`LibraryPosition::TopOrBottom`]: "Its owner puts it on their choice of the top or bottom
/// of their library." Each card's owner is asked as the instruction is reached
/// (see [CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)), a yes for the top, and
/// the card goes there before the next is asked about. A card in a shared graveyard has no
/// owner, and the player who performs the instruction is asked instead. The outcome is the
/// cards that are in a library.
fn put_at_owners_choice<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Stop> {
    let objects = run.scene().objects(objects);
    run.remember(objects)?;
    let top_or_bottom =
        Prompt::new(Purpose::TopOrBottom).places(prompt::Place::Top, prompt::Place::Bottom);
    let taker = run.taker();
    for &slot in run.in_game_order(objects)?.iter() {
        let (game, resolution) = run.resolving();
        let object = game.state.object_ref(slot);
        let owner = game.state.object(slot).owner().unwrap_or(taker);
        let about = Bitboard::single(slot);
        let top = choices::yes_no(game, resolution, owner, top_or_bottom, about)?;
        put_into(
            game,
            owner,
            object,
            if top { Place::Top } else { Place::Bottom },
        )?;
        game.sink.note(Event::TopOrBottom { player: owner, top });
    }
    Ok(run.now_in(objects, Zone::Library))
}

/// [`LibraryPosition::TopAnyOrder`] and [`LibraryPosition::BottomAnyOrder`]: the cards go to
/// their owners' libraries at `place` in one batch, and then each owner, in turn order,
/// arranges their own there
/// ([CR 401.4](https://yawgatog.com/resources/magic-rules/#R4014)): "If an effect puts two or
/// more cards in a specific position in a library at the same time, the owner of those cards
/// may arrange them in any order. That library's owner doesn't reveal the order in which the
/// cards go into the library." A card already in its library is moved within it. A card of a
/// shared library has no owner, and the player who performs the instruction arranges it. The
/// outcome is the cards that are in a library.
#[cold]
#[inline(never)]
fn put_in_any_order<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    place: Place,
) -> Result<Outcome<L>, Stop> {
    let all = run.scene().objects(objects);
    let moving = run.elsewhere_than(objects, Zone::Library);
    let taker = run.taker();
    if !moving.is_empty() {
        run.remember(moving)?;
        let game = run.game();
        let rest = crate::stack::unstack(game, moving, Zone::Library)?;
        let (to, reason, entry) = (Zone::Library, Reason::Effect, Entry::default());
        let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
        event::move_batch_to_by(s, t, sink, taker, rest, to, place, reason, entry)?;
    }
    let placed = run.now_in(all, Zone::Library);
    for owner in run.in_turn_order(Players::EachPlayer) {
        let (game, resolution) = run.resolving();
        let s = &*game.state;
        let theirs = placed
            .objects
            .filter(|slot| s.object(slot).owner().unwrap_or(taker) == owner);
        arrange_in_place(game, resolution, owner, theirs, place)?;
    }
    Ok(placed)
}

/// `owner` arranges `cards`, all in their library, at `place` (CR 401.4): one pick for each
/// card while the cards left are not all interchangeable (§7.2), from the top down. Each card
/// on the bottom goes under the ones picked before it, and each on top above the ones picked
/// after it. Every card is moved to `place` before the first pick, so that the cards being
/// arranged lie together there while their owner is asked. Cards that are all alike, or one
/// card, ask nothing, but are still moved to `place`: one already deep in the library goes
/// there too. The other players forget the cards' order first when there is one to hide.
fn arrange_in_place<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    owner: Seat,
    cards: Bitboard<L::Slot>,
    place: Place,
) -> Result<(), Stop> {
    let alike = |s: &State<L>, cards| crate::engine::collapse(s, cards).count() < 2;
    if !alike(game.state, cards) {
        game.state.hide_library_order(owner, cards);
    }
    // A card chosen from deep in the library goes to `place` with the rest before the owner
    // is asked, so that a prompt showing that end of the library shows exactly these cards.
    for &slot in game.state.in_game_order(game.table, cards)?.iter() {
        let state = &mut *game.state;
        if let Some(card) = state.card_in(state.object_ref(slot), Library) {
            state.reorder_library(card, place)?;
        }
    }
    let to = if place == Place::Top {
        prompt::Place::Top
    } else {
        prompt::Place::Bottom
    };
    let arrange = Prompt::new(Purpose::Arrange).places(to, to);
    let mut left = cards;
    let mut order: L::Queue<L::Slot, 64> = Default::default();
    while !alike(game.state, left) {
        let count = u16::try_from(left.count()).unwrap_or(u16::MAX);
        let pick = arrange.count(count).part(Part::Second);
        let slot = choices::pick(game, resolution, owner, left, pick)?;
        left.remove(slot);
        order.push(slot)?;
    }
    for &slot in game.state.in_game_order(game.table, left)?.iter() {
        order.push(slot)?;
    }
    let state = &mut *game.state;
    let mut place_one = |slot: L::Slot| -> Result<(), Full> {
        match state.card_in(state.object_ref(slot), Library) {
            Some(card) => state.reorder_library(card, place),
            None => Ok(()),
        }
    };
    if place == Place::Top {
        order.iter().rev().try_for_each(|&slot| place_one(slot))?;
    } else {
        order.iter().try_for_each(|&slot| place_one(slot))?;
    }
    Ok(())
}

/// [`Effect::PutBack`](vellum_card::Effect::PutBack): "[Player] puts [count] cards from their
/// hand on top of their library in any order" (CR 401.4). The outcome is the cards put
/// there.
pub(crate) fn put_back_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    let mut put = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        put |= put_back(game, resolution, player, count)?;
    }
    Ok(Outcome::acted_on(run.state(), put))
}

/// [`Effect::PutAnyOnBottom`](vellum_card::Effect::PutAnyOnBottom): the outcome counts
/// the cards that reached the library, including zero when the player keeps their hand.
#[cold]
pub(crate) fn put_any_on_bottom_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
) -> Result<Outcome<L>, Stop> {
    let mut outcome = Outcome::NOTHING;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let put = put_any_on_bottom(game, resolution, player)?;
        outcome = outcome.with(run.now_in(put, Zone::Library))?;
    }
    Ok(outcome)
}

/// [`Effect::Dig`](vellum_card::Effect::Dig): "[Player] looks at the top [look] cards of
/// their library", takes some into their hand, puts `top` on top, and puts the rest where
/// `rest` names (CR 401.2, CR 401.4). The outcome is the cards taken.
pub(crate) fn dig_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    look: Amount,
    take: Taken,
    top: u8,
    top_optional: bool,
    rest: LibraryRest,
) -> Result<Outcome<L>, Stop> {
    let look = run.scene().count_amount(look)?;
    // See CR 608.2c: "The controller of the spell or ability follows its instructions in
    // the order written." Determine which instruction to follow before any cards move.
    let take = if let Taken::PutIf {
        base,
        condition,
        instead,
    } = take
    {
        Taken::Put(if run.scene().try_holds(condition)? {
            instead
        } else {
            base
        })
    } else {
        take
    };
    let mut taken = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        taken |= dig(
            game,
            resolution,
            player,
            look,
            take,
            top,
            top_optional,
            rest,
        )?;
    }
    Ok(Outcome::acted_on(run.state(), taken))
}
