//! The Ring tempts you ([CR 701.54](https://yawgatog.com/resources/magic-rules/#R70154)).
//!
//! Implements: CR 701.54

use vellum_card::{Players, Prompt, Purpose, Types};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::replacement::event::{Event, EventKind};
use crate::resolution::Resolution;
use crate::zones::emblems;

/// The Ring tempts `player` ([CR 701.54a]): "Each time the Ring tempts you, choose a creature
/// you control. That creature becomes your Ring-bearer until another creature becomes your
/// Ring-bearer or another player gains control of it." First their emblem named The Ring
/// gains its next ability ([CR 701.54c]): "If a player doesn’t have an emblem named The Ring at
/// the time the Ring tempts them, they get an emblem named The Ring before choosing a creature
/// to be their Ring-bearer." The choice is no target, so hexproof doesn't stop it, and
/// the creature already their Ring-bearer may be chosen again. A player with no creature
/// chooses none, and the Ring has still tempted them ([CR 701.54d]): "The Ring tempts a player
/// whenever they complete the actions in 701.54a, even if some or all of those actions were
/// impossible." So the event that "whenever the Ring tempts you" triggers on is raised
/// either way, only in a game whose cards listen to it.
///
/// [CR 701.54a]: https://yawgatog.com/resources/magic-rules/#R70154a
/// [CR 701.54c]: https://yawgatog.com/resources/magic-rules/#R70154c
/// [CR 701.54d]: https://yawgatog.com/resources/magic-rules/#R70154d
pub fn tempt<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
) -> Result<(), Stop> {
    level_up(game, player)?;
    // The emblem's new ability may change permanents, and the choice reads them as they are.
    layers::refresh(game.state, game.table, game.sink)?;
    let creatures = creatures_of(game, player);
    if !creatures.is_empty() {
        let prompt = Prompt::new(Purpose::RingBearer).most(1);
        let bearer = choices::pick(game, resolution, player, creatures, prompt)?;
        game.state.set_ring_bearer(player, bearer)?;
    }
    if game.table.listens_anywhere().hears(EventKind::RingTempted) {
        crate::stack::trigger::match_event(game.state, game.table, &Event::RingTempted { player })?;
    }
    Ok(())
}

/// Gives `player` the Ring's emblem of the next level ([CR 701.54c]): the first if they have
/// none, and none past the fourth, the last ability it can gain.
///
/// # Panics
///
/// If the game's table lacks the emblem: a card that makes the Ring tempt lists every level
/// of it among what it creates.
///
/// [CR 701.54c]: https://yawgatog.com/resources/magic-rules/#R70154c
fn level_up<L: Layout>(game: &mut Game<'_, L>, player: Seat) -> Result<(), Full> {
    let t = game.table;
    let held = (game.state.player(player).emblems().iter())
        .find_map(|&card| t.ring_level_of(card).map(|level| (card, level)));
    let next = |level: u8| {
        let (card, _) = t
            .ring_level(level)
            .expect("the Ring's emblem in the game's table");
        card
    };
    match held {
        None => emblems::create(game, player, next(1)),
        Some((_, 4..)) => Ok(()),
        Some((card, level)) => {
            game.state.replace_emblem(player, card, next(level + 1));
            Ok(())
        }
    }
}

/// The creatures `player` controls, any of which may become their Ring-bearer.
fn creatures_of<L: Layout>(game: &Game<'_, L>, player: Seat) -> Bitboard<L::Slot> {
    let (s, t) = (game.state(), game.table());
    s.permanents()
        .slots()
        .filter(|slot| s.controller(slot) == player && s.types(t, slot).contains(Types::CREATURE))
}

/// [`Effect::RingTempts`](vellum_card::Effect::RingTempts): "the Ring tempts [players]",
/// each in turn order (see CR 101.4). The outcome is nothing: no later instruction of a
/// printed card names the Ring-bearer chosen.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
) -> Result<Outcome<L>, Stop> {
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        tempt(game, resolution, player)?;
    }
    Ok(Outcome::NOTHING)
}
