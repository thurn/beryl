//! Search ([CR 701.23](https://yawgatog.com/resources/magic-rules/#R70123)).
//!
//! Implements: CR 701.23

use vellum_card::{Amount, Found, Objects, Players, prompt};

use crate::actions::{reveal, shuffle};
use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::casting::start::cast_during_resolution;
use crate::decision::Opt;
use crate::filter::{Evaluate, Filter};
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Event, Reason};
use crate::resolution::Resolution;
use crate::state::{Zone, ZoneKey};
use crate::table::Capability;
use crate::zones;

/// `player` searches `owner`'s library for `n` cards that pass `filter`
/// ([CR 701.23a](https://yawgatog.com/resources/magic-rules/#R70123a)): "To search for a card
/// in a zone, look at all cards in that zone (even if it's a hidden zone) and find a card that
/// matches the given description." When `filter` states a quality (anything other than
/// [`Filter::Any`]), the player may find fewer or none
/// ([CR 701.23b](https://yawgatog.com/resources/magic-rules/#R70123b)): "If a player is
/// searching a hidden zone for cards with a stated quality, such as a card with a certain card
/// type or color, that player isn't required to find some or all of those cards even if they're
/// present in that zone." Otherwise the player must find as many cards as the library holds up
/// to `n`, and [`Opt::Done`](crate::decision::Opt::Done) is not offered while matching cards
/// remain. Returns the cards found, still in the library: the caller says where they go,
/// whether they are revealed
/// ([CR 701.23e](https://yawgatog.com/resources/magic-rules/#R70123e)), and shuffles. `x` is
/// the value of X the filter reads, as "a creature card with mana value X or less" does: the
/// resolving spell's.
#[inline]
pub fn search_library<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    owner: Seat,
    filter: Filter,
    n: u32,
    x: u32,
) -> Result<Bitboard<L::Slot>, Stop> {
    let min = if filter == Filter::Any { n } else { 0 };
    let prompt = Prompt::new(Purpose::Search).most(u16::try_from(n).unwrap_or(u16::MAX));
    // The prompt names what the search finds, as the card says it.
    resolution.described_by(filter, |resolution| {
        if game.table.can(Capability::CastWhileSearching) && player == owner && n != 0 {
            return search_with_casts(game, resolution, player, filter, min, n, prompt, x);
        }
        let library = game.state.zone(ZoneKey::Of(owner, Zone::Library));
        zones::look_at(game, player, library);
        let words = resolution.words(game);
        let found = filter.select_x(game.state, game.table, library, player, &words, x);
        let limit = n.min(found.count());
        choices::pick_up_to(
            game,
            resolution,
            player,
            found,
            min.min(limit),
            limit,
            prompt,
        )
    })
}

/// A card in the player's own library can permit a cast before any card has been found.
/// See [CR 608.2g]: "That spell becomes the topmost object on the stack, and the currently
/// resolving spell or ability continues to resolve". The cast or its payment can change
/// the library, so each question uses the cards that are still there.
///
/// [CR 608.2g]: https://yawgatog.com/resources/magic-rules/#R6082g
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face the player may cast while searching"
)]
#[allow(clippy::too_many_arguments)]
fn search_with_casts<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    filter: Filter,
    min: u32,
    n: u32,
    prompt: Prompt,
    x: u32,
) -> Result<Bitboard<L::Slot>, Stop> {
    loop {
        let library = game.state.zone(ZoneKey::Of(player, Zone::Library));
        zones::look_at(game, player, library);
        let words = resolution.words(game);
        let found = filter.select_x(game.state, game.table, library, player, &words, x);
        let must_find = min > 0 && !found.is_empty();
        let pick =
            choices::search_pick(game, resolution, player, found, library, must_find, prompt)?;
        if let Opt::Cast { slot, face, .. } = pick {
            if cfg!(debug_assertions) {
                let def = game
                    .state
                    .card_def(game.table, slot)
                    .expect("a card offered to cast");
                for ability in def.face(face).abilities {
                    if ability.permits_cast_while_searching() {
                        crate::coverage::hit(ability);
                    }
                }
            }
            cast_during_resolution(game, resolution, player, pick, false)?;
            continue;
        }
        let Opt::Object(slot) = pick else {
            debug_assert_eq!(pick, Opt::Done);
            return Ok(Bitboard::EMPTY);
        };
        let first = Bitboard::single(slot);
        let rest = choices::pick_up_to(
            game,
            resolution,
            player,
            found & !first,
            // Minimum remaining cards to find floors at 0 once satisfied.
            min.saturating_sub(1),
            n - 1,
            prompt,
        )?;
        return Ok(first | rest);
    }
}

/// [`Effect::Search`](vellum_card::Effect::Search): "[Player] searches their library for
/// [count] [filter] cards" (CR 701.23a). [`Found`] says where they go and when the
/// library is shuffled. The cards found are revealed where the effect says so
/// ([CR 701.23e](https://yawgatog.com/resources/magic-rules/#R70123e)): "If the effect that
/// contains the search instruction doesn't also contain instructions to reveal the found
/// card(s), then they're not revealed." A player who finds nothing shuffles all the same
/// ([`shuffle::shuffle`]); one told to search for no cards does neither. The outcome is the
/// cards found.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    filter: Filter,
    count: Amount,
    found: Found,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    if count == 0 {
        return Ok(Outcome::NOTHING);
    }
    let x = run.scene().count_amount(Amount::X)?;
    let mut all = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let cards = search_library(game, resolution, player, player, filter, count, x)?;
        match found {
            Found::ToHand => {
                for &slot in game.state.in_game_order(game.table, cards)?.iter() {
                    let card = game.state.object_ref(slot);
                    zones::move_to_by(game, player, card, Zone::Hand, Reason::Effect)?;
                }
            }
            Found::RevealToHand => {
                for &slot in game.state.in_game_order(game.table, cards)?.iter() {
                    reveal::reveal(game, player, slot);
                    let card = game.state.object_ref(slot);
                    zones::move_to_by(game, player, card, Zone::Hand, Reason::Effect)?;
                }
            }
            Found::OntoBattlefield => {
                zones::put_onto_battlefield_by(game, player, cards)?;
            }
            Found::OntoBattlefieldTapped => {
                zones::put_onto_battlefield_tapped(game, player, cards)?;
            }
            Found::IntoGraveyard => {
                zones::move_all_by(game, player, cards, Zone::Graveyard, Reason::Effect)?;
            }
            Found::Exile => {
                zones::move_all_by(game, player, cards, Zone::Exile, Reason::Effect)?;
            }
            // The definition check refuses it until face-down exile is built.
            Found::ExileFaceDown => crate::interpret::no_primitive(&found),
            Found::OnTopAfterShuffle | Found::RevealOnTopAfterShuffle => {
                let show = (found == Found::RevealOnTopAfterShuffle).then_some(player);
                all |= shuffle_then_put_on_top(game, resolution, player, cards, show)?;
                continue;
            }
        }
        shuffle::shuffle(game, player)?;
        all |= cards;
    }
    Ok(Outcome::acted_on(run.state(), all))
}

/// [`Effect::ChooseCards`](vellum_card::Effect::ChooseCards): "[Player] searches [zones] for
/// [count] cards", as Doomsday searches "your library and graveyard for five cards". The
/// player looks at the cards of a hidden zone among them
/// ([CR 701.23a](https://yawgatog.com/resources/magic-rules/#R70123a)): "look at all cards in
/// that zone (even if it's a hidden zone)". With no quality stated, they must find as many as
/// there are up to `count` (see CR 701.23b), so the pick offers no end, and with no more than
/// that, all of them are found unasked. Nothing is revealed
/// ([CR 701.23e](https://yawgatog.com/resources/magic-rules/#R70123e)): "If the effect that
/// contains the search instruction doesn't also contain instructions to reveal the found
/// card(s), then they're not revealed." Nothing is shuffled: the instructions after say what
/// happens to the cards found, which are the outcome.
#[cold]
#[inline(never)]
pub(crate) fn cards_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    among: Objects,
    count: Amount,
    prompt: Prompt,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    let candidates = run.scene().objects(among);
    let Some(player) = run.one(players) else {
        return Ok(Outcome::NOTHING);
    };
    if count == 0 || candidates.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    if count >= candidates.count() {
        return Ok(Outcome::acted_on(run.state(), candidates));
    }
    let (game, resolution) = run.resolving();
    let s = &*game.state;
    let hidden = candidates.filter(|slot| !s.object(slot).zone().is_public());
    zones::look_at(game, player, hidden);
    let prompt = prompt.most(u16::try_from(count).unwrap_or(u16::MAX));
    let found = choices::pick_up_to(game, resolution, player, candidates, count, count, prompt)?;
    Ok(Outcome::acted_on(run.state(), found))
}

/// [`Effect::SearchZones`](vellum_card::Effect::SearchZones): "[Searcher] searches [owner]'s
/// [zones] for [count] [filter] cards", as Surgical Extraction searches "its owner's
/// graveyard, hand, and library". One pick covers every zone. The searcher looks at every card
/// of a hidden zone among them
/// ([CR 701.23a](https://yawgatog.com/resources/magic-rules/#R70123a)): "look at all cards in
/// that zone (even if it's a hidden zone)", and no other player sees them. With a quality
/// stated, they may find fewer or none
/// ([CR 701.23b](https://yawgatog.com/resources/magic-rules/#R70123b)): "that player isn't
/// required to find some or all of those cards even if they're present in that zone." Nothing
/// is revealed (CR 701.23e). A library searched is shuffled by its owner, whether or not
/// anything was found in it. The outcome is the cards found.
///
/// Out of line: a game without a card that searches so never comes here.
#[cold]
#[inline(never)]
pub(crate) fn zones_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    searcher: Players,
    owner: Players,
    zones: &[Zone],
    filter: Filter,
    count: Amount,
    found: Found,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    let (Some(searcher), Some(owner)) = (run.one(searcher), run.one(owner)) else {
        return Ok(Outcome::NOTHING);
    };
    if count == 0 {
        return Ok(Outcome::NOTHING);
    }
    let mut looked_through = Bitboard::EMPTY;
    for &zone in zones {
        looked_through |= run.state().zone(ZoneKey::Of(owner, zone));
    }
    let candidates = run.scene().passing(looked_through, filter);
    let (game, resolution) = run.resolving();
    let s = &*game.state;
    let hidden = looked_through.filter(|slot| !s.object(slot).zone().is_public());
    zones::look_at(game, searcher, hidden);
    let limit = count.min(candidates.count());
    let min = if filter == Filter::Any { limit } else { 0 };
    // The prompt says where the cards found go where that is exile, which a UI words as its
    // own browser (Arena's "Exile").
    let place = match found {
        Found::Exile | Found::ExileFaceDown => prompt::Place::Exile,
        Found::ToHand
        | Found::RevealToHand
        | Found::OntoBattlefield
        | Found::OntoBattlefieldTapped
        | Found::IntoGraveyard
        | Found::OnTopAfterShuffle
        | Found::RevealOnTopAfterShuffle => prompt::Place::None,
    };
    let prompt = Prompt::new(Purpose::Search)
        .most(u16::try_from(count).unwrap_or(u16::MAX))
        .places(place, prompt::Place::None);
    let cards = resolution.described_by(filter, |resolution| {
        choices::pick_up_to(game, resolution, searcher, candidates, min, limit, prompt)
    })?;
    match found {
        Found::Exile => zones::move_all_by(game, searcher, cards, Zone::Exile, Reason::Effect)?,
        // The definition check refuses it until face-down exile is built.
        Found::ExileFaceDown => crate::interpret::no_primitive(&found),
        Found::IntoGraveyard => {
            zones::move_all_by(game, searcher, cards, Zone::Graveyard, Reason::Effect)?;
        }
        Found::ToHand | Found::RevealToHand => {
            for &slot in game.state.in_game_order(game.table, cards)?.iter() {
                if found == Found::RevealToHand {
                    reveal::reveal(game, searcher, slot);
                }
                let card = game.state.object_ref(slot);
                zones::move_to_by(game, searcher, card, Zone::Hand, Reason::Effect)?;
            }
        }
        Found::OntoBattlefield => zones::put_onto_battlefield_by(game, searcher, cards)?,
        Found::OntoBattlefieldTapped => zones::put_onto_battlefield_tapped(game, searcher, cards)?,
        Found::OnTopAfterShuffle | Found::RevealOnTopAfterShuffle => {
            let show = (found == Found::RevealOnTopAfterShuffle).then_some(searcher);
            let placed = shuffle_then_put_on_top(game, resolution, owner, cards, show)?;
            return Ok(Outcome::acted_on(game.state, placed));
        }
    }
    if zones.contains(&Zone::Library) {
        shuffle::shuffle(game, owner)?;
    }
    Ok(Outcome::acted_on(game.state, cards))
}

/// The selected cards are revealed if the instruction says so (CR 701.23e).
/// They stay in the library while the others are shuffled.
/// See [CR 701.24b]: "all the cards in that library except those are shuffled."
/// The player orders multiple picks themselves. See [CR 401.4]: "That library's
/// owner doesn't reveal the order in which the cards go into the library."
///
/// [CR 701.24b]: https://yawgatog.com/resources/magic-rules/#R70124b
/// [CR 401.4]: https://yawgatog.com/resources/magic-rules/#R4014
#[cold]
#[inline(never)]
fn shuffle_then_put_on_top<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
    reveal_by: Option<Seat>,
) -> Result<Bitboard<L::Slot>, Stop> {
    if let Some(searcher) = reveal_by {
        for &slot in game.state.in_game_order(game.table, cards)?.iter() {
            reveal::reveal(game, searcher, slot);
        }
    }
    if cards.is_empty() {
        shuffle::shuffle(game, player)?;
        return Ok(cards);
    }
    if cards.count() > 1 {
        let prompt = Prompt::new(Purpose::Arrange).places(prompt::Place::Top, prompt::Place::Top);
        let mut unordered = cards;
        zones::library::order_on_top(game, resolution, player, &mut unordered, prompt, None)?;
    }
    let placed = game.state.shuffle_library_under(player, cards)?;
    game.sink.note(Event::LibraryShuffled { player });
    // Everyone can identify a single revealed card on top. For multiple cards,
    // only the ordering player knows which card is at each position (see CR 401.4).
    if reveal_by.is_some() && placed.sole().is_some() {
        for viewer in game.state.players().without(player).in_seat_order() {
            game.state.look(game.sink, viewer, placed);
        }
    }
    // Emit from the bottom up, so each card lands above the ones already placed.
    let library = game.state.library(player);
    let start = library.len() - usize::try_from(placed.count()).expect("library count fits usize");
    for &slot in &library[start..] {
        game.sink
            .note(Event::LibraryCardPlacedOnTop { player, slot });
    }
    Ok(placed)
}
