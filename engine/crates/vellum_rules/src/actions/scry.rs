//! Scry ([CR 701.22](https://yawgatog.com/resources/magic-rules/#R70122)).
//!
//! Implements: CR 701.22

use vellum_card::{Amount, Players, prompt};

use crate::bitboard::Bitboard;
use crate::card::{Flow, Part, Prompt, Purpose, Stop};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Number, Queue};
use crate::replacement::event::Event;
use crate::resolution::Resolution;
use crate::zone::Place;
use crate::zones::library;
use vellum_kernel::reference::Library;

/// `player` scries `n`
/// ([CR 701.22a](https://yawgatog.com/resources/magic-rules/#R70122a)): "To 'scry N' means
/// to look at the top N cards of your library, then put any number of them on the bottom
/// of your library in any order and the rest on top of your library in any order."
///
/// The cards for the bottom are chosen one at a time, each going under the ones before,
/// until the player is done; then those left are chosen one at a time from the top down.
/// Every arrangement is one sequence of answers. [CR 701.22b](https://yawgatog.com/resources/magic-rules/#R70122b):
/// "If a player is instructed to scry 0, no scry event occurs."
pub fn scry<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    n: u32,
) -> Flow {
    let mut left = library::top(game.state, player, n);
    // One prompt: the cards for the bottom, at most all of them, then the order of the
    // rest on top.
    let scry = Prompt::new(Purpose::Scry)
        .count(u16::try_from(left.count()).unwrap_or(u16::MAX))
        .places(prompt::Place::Bottom, prompt::Place::Top);
    game.state.look(game.sink, player, left);
    let mut bottom = 0u32;
    while !left.is_empty() {
        let bottom_pick = scry
            .most(u16::try_from(left.count()).unwrap_or(u16::MAX))
            .part(Part::First);
        let Some(slot) = choices::pick_or_end(game, resolution, player, left, bottom_pick)? else {
            break;
        };
        let s = &mut *game.state;
        let card = s
            .card_in(s.object_ref(slot), Library)
            .expect("a card selected from the library");
        s.reorder_library(card, Place::Bottom)?;
        left.remove(slot);
        bottom += 1;
    }
    let top = order_on_top(game, resolution, player, left, scry)?;
    if n > 0 {
        let bottom = L::Count::try_from_i64(i64::from(bottom)).ok_or(Full::here())?;
        game.sink.note(Event::Scry {
            player,
            top,
            bottom,
        });
    }
    Ok(())
}

/// Asks for the cards still in the library from the top down, then puts them in that order.
pub(super) fn order_on_top<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    mut left: Bitboard<L::Slot>,
    prompt: Prompt,
) -> Result<L::Count, Stop> {
    let mut order: L::Queue<L::Slot, 60> = Default::default();
    while left.count() > 1 {
        let slot = choices::pick(game, resolution, player, left, prompt.part(Part::Second))?;
        left.remove(slot);
        order.push(slot)?;
    }
    if let Some(slot) = left.sole() {
        order.push(slot)?;
    }
    for &slot in order.iter().rev() {
        let s = &mut *game.state;
        let card = s
            .card_in(s.object_ref(slot), Library)
            .expect("a card selected from the library");
        s.reorder_library(card, Place::Top)?;
    }
    let count = i64::try_from(order.len()).map_err(|_| Full::here())?;
    Ok(L::Count::try_from_i64(count).ok_or(Full::here())?)
}

/// [`Effect::Scry`](vellum_card::Effect::Scry): "[Player] scries [count]." The outcome is the
/// number of cards looked at.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    let mut looked = 0;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        looked += library::top(game.state, player, count).count();
        scry(game, resolution, player, count)?;
    }
    Ok(Outcome::of(Bitboard::EMPTY, looked)?)
}
