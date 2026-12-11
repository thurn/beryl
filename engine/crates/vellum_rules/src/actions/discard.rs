//! Discard ([CR 701.9](https://yawgatog.com/resources/magic-rules/#R7019)).
//!
//! Implements: CR 701.9

use vellum_card::{Amount, Objects, Players};

use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Entry, Reason};
use crate::resolution::Resolution;
use crate::state::{Zone, ZoneKey};
use crate::zones;
use vellum_kernel::reference::{CardIn, Hand};

/// Discards a card from its owner's hand
/// ([CR 701.9a](https://yawgatog.com/resources/magic-rules/#R7019a)): "To discard a card,
/// move it from its owner's hand to that player's graveyard." One that has left the hand since
/// is not discarded (see CR 400.7).
#[inline]
pub fn discard<L: Layout>(game: &mut Game<'_, L>, card: CardIn<Hand, L>) -> Result<(), Full> {
    // In a game whose players share a graveyard, a discarded card has no owner once it is
    // there, so the move names its discarder for the discard triggers to read. A card with no
    // owner is in a shared zone, so it has left the hand and is not discarded.
    let Some(discarder) = game.state.object(card.slot()).owner() else {
        return Ok(());
    };
    zones::move_to_by(
        game,
        discarder,
        card.into(),
        Zone::Graveyard,
        Reason::Discard,
    )
}

/// `player` discards `n` cards of their choice, or their whole hand if it has fewer
/// ([CR 701.9b](https://yawgatog.com/resources/magic-rules/#R7019b)): "By default, effects
/// that cause a player to discard a card allow the affected player to choose which card to
/// discard." One pick for each: the picks of one prompt, which says at each how many are
/// still to discard. Returns the cards, in the graveyard.
pub fn discard_cards<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    n: u32,
) -> Result<Bitboard<L::Slot>, Stop> {
    let mut discarded = Bitboard::EMPTY;
    for remaining in (1..=n).rev() {
        let hand = game.state.zone(ZoneKey::Of(player, Zone::Hand));
        if hand.is_empty() {
            break;
        }
        let left = u16::try_from(remaining.min(hand.count())).unwrap_or(u16::MAX);
        let Some(card) = discard_of(game, resolution, player, hand, left)? else {
            break;
        };
        discarded.insert(card);
    }
    Ok(discarded)
}

/// `player` discards one of `cards`, cards in their hand, of their choice (CR 701.9b), as
/// when told to discard a card of some kind. Returns the card discarded, or `None` when there
/// is none to discard.
pub fn discard_one_of<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Result<Option<L::Slot>, Stop> {
    discard_of(game, resolution, player, cards, 1)
}

/// One discard of `left` still to make, among `cards`.
fn discard_of<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    cards: Bitboard<L::Slot>,
    left: u16,
) -> Result<Option<L::Slot>, Stop> {
    debug_assert!((cards & !game.state.zone(ZoneKey::Of(player, Zone::Hand))).is_empty());
    if cards.is_empty() {
        return Ok(None);
    }
    let prompt = Prompt::new(Purpose::Discard).most(left);
    let slot = choices::pick(game, resolution, player, cards, prompt)?;
    discard_picked(game, slot)?;
    Ok(Some(slot))
}

fn discard_picked<L: Layout>(game: &mut Game<'_, L>, slot: L::Slot) -> Result<(), Full> {
    // A token that has left the battlefield can't move to another zone (see CR 111.8), so one
    // picked from a hand stays there.
    if let Some(card) = game.state.card_in(game.state.object_ref(slot), Hand) {
        discard(game, card)?;
    }
    Ok(())
}

/// The player may discard a card of their choice (CR 701.9b). Both decisions name the
/// same hand so the client can offer the card choices and Decline on one screen.
pub(crate) fn optional_one<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Seat,
) -> Result<Outcome<L>, Stop> {
    let (game, resolution) = run.resolving();
    let hand = game.state.zone(ZoneKey::Of(player, Zone::Hand));
    let prompt = Prompt::new(Purpose::Discard).most(1);
    let Some(slot) = choices::may_pick(game, resolution, player, hand, prompt)? else {
        return Ok(Outcome::NOTHING);
    };
    discard_picked(game, slot)?;
    Ok(Outcome::acted_on(game.state, [slot].into_iter().collect()))
}

/// [`Effect::Discard`](vellum_card::Effect::Discard): "[Player] discards [count] cards", each
/// of their choice (CR 701.9b), or their whole hand if it has fewer
/// (see [CR 609.3](https://yawgatog.com/resources/magic-rules/#R6093)). The outcome is the cards
/// discarded.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    // Discarding the whole hand requires no choice. Move all the cards together
    // (see CR 701.9a), even in a layout that can hold more than 255 cards.
    if players == Players::You
        && matches!(count, Amount::Count(cards) if *cards == vellum_card::prelude::hand_of(&Players::You))
    {
        let cards = run
            .scene()
            .objects(vellum_card::prelude::hand_of(&Players::You));
        let you = run.you();
        let game = run.game();
        let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
        let (to, reason, entry) = (Zone::Graveyard, Reason::Discard, Entry::default());
        event::move_batch_by(s, t, sink, you, cards, to, reason, entry)?;
        return Ok(Outcome::acted_on(run.state(), cards));
    }
    let count = run.scene().count_amount(count)?;
    let mut discarded = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        discarded |= discard_cards(game, resolution, player, count)?;
    }
    Ok(Outcome::acted_on(run.state(), discarded))
}

/// The owners discard the named cards from their hands (CR 701.9a).
#[cold]
#[inline(never)]
pub(crate) fn named_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    cards: Objects,
) -> Result<Outcome<L>, Stop> {
    let state = run.state();
    let cards = run.scene().objects(cards) & state.in_zone(Zone::Hand);
    let discarded = cards.filter(|slot| state.card_in(state.object_ref(slot), Hand).is_some());
    discard_batch(run, discarded)
}

/// The player may discard up to the given number of cards of their choice (CR 701.9b).
/// Each pick can end the selection. The chosen cards are discarded together (CR 701.9a).
#[cold]
#[inline(never)]
pub(crate) fn up_to_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    if count == 0 {
        return Ok(Outcome::NOTHING);
    }
    let mut chosen = Bitboard::EMPTY;
    // See CR 101.4: the players make their choices in turn order, then "the actions happen
    // simultaneously."
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let hand = game.state.cards_in(player, Hand).slots();
        let limit = count.min(hand.count());
        let shown = u16::try_from(limit).unwrap_or(u16::MAX);
        let prompt = Prompt::new(Purpose::Discard).count(shown).most(shown);
        chosen |= choices::pick_up_to(game, resolution, player, hand, 0, limit, prompt)?;
    }
    discard_batch(run, chosen)
}

/// Discards an ordered sample of the player's hand without replacement
/// ([CR 701.9b]): "Some effects, however, require a random discard or allow another
/// player to choose which card is discarded." All selected cards move simultaneously
/// (see [CR 608.2f]). If there are fewer cards than requested, all are discarded
/// (see [CR 609.3]).
///
/// [CR 701.9b]: https://yawgatog.com/resources/magic-rules/#R7019b
/// [CR 608.2f]: https://yawgatog.com/resources/magic-rules/#R6082f
/// [CR 609.3]: https://yawgatog.com/resources/magic-rules/#R6093
#[cold]
#[inline(never)]
pub(crate) fn at_random_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().value(count)?.max(0);
    if count == 0 {
        return Ok(Outcome::NOTHING);
    }
    let you = run.you();
    let mut ordered = L::Queue::<L::Slot, 128>::default();
    let mut discarded = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let game = run.game();
        let mut hand = game.state.cards_in(player, Hand).slots();
        crate::chance::track_discard_candidates(
            game.state, game.table, game.sink, player, hand, count,
        );
        for _ in 0..count.min(i64::from(hand.count())) {
            let slot = crate::chance::pick_at_random(game.state, game.table, game.sink, hand)?;
            hand.remove(slot);
            ordered.push(slot)?;
            discarded.insert(slot);
        }
    }
    if !discarded.is_empty() {
        let game = run.game();
        event::discard_in_order(game.state, game.table, game.sink, you, ordered.as_slice())?;
    }
    Ok(Outcome::acted_on(run.state(), discarded))
}

/// Moves the chosen hand cards as one discard (CR 701.9a). The shared-zone move records each
/// card's own discarder before it enters the shared graveyard.
fn discard_batch<L: Layout>(
    run: &mut Run<'_, '_, L>,
    cards: Bitboard<L::Slot>,
) -> Result<Outcome<L>, Stop> {
    if !cards.is_empty() {
        let you = run.you();
        zones::move_all_by(run.game(), you, cards, Zone::Graveyard, Reason::Discard)?;
    }
    Ok(Outcome::acted_on(run.state(), cards))
}
