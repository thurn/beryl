//! Proliferate ([CR 701.34a]): choosing permanents and players that have counters, then giving
//! each one more counter of each kind it has.
//!
//! [CR 701.34a]: https://yawgatog.com/resources/magic-rules/#R70134a
//!
//! Implements: CR 701.34a

use vellum_kernel::Number as _;

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::resolution::Resolution;
use crate::state::CounterKind;

use super::counters;

/// The most kinds of counter one permanent or player is given at once in `Small`; one more
/// makes the game continue in `Large`.
const KINDS: usize = 8;

/// [`Effect::Proliferate`](vellum_card::Effect::Proliferate) ([CR 701.34a]): "To proliferate
/// means to choose any number of permanents and/or players that have a counter, then give each
/// one additional counter of each kind that permanent or player already has."
///
/// The controller of what resolves picks one candidate at a time ([`Purpose::Proliferate`]),
/// each pick leaving the list, until they end the choice; with no candidate nothing is asked.
/// Then each chosen permanent gets its counters, in battlefield order, by an effect (so the
/// replacement effects of counters apply), and then each chosen player, in seat order. The
/// outcome is the permanents chosen.
///
/// [CR 701.34a]: https://yawgatog.com/resources/magic-rules/#R70134a
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(run: &mut Run<'_, '_, L>) -> Result<Outcome<L>, Stop> {
    let (game, resolution) = run.resolving();
    let (permanents, players) = choose(game, resolution)?;
    let mut left = game.state.permanents_in(permanents);
    // One proliferation puts all its counters at once.
    let mut together = counters::listened(game.table).then(counters::Together::new);
    while let Some(object) = game.state.next_permanent(&mut left) {
        // The kinds it has as it is given them: a replacement effect on an earlier kind
        // may have added another, which "already has" does not count.
        let kinds = kinds::<L>(
            game.state
                .counters(object.slot())
                .iter()
                .map(|(kind, _)| kind),
        )?;
        for &kind in kinds.as_slice() {
            let kind = CounterKind::ALL[usize::from(kind)];
            match &mut together {
                Some(together) => together.add(game, object, kind, L::Count::ONE)?,
                None => counters::add(game, object, kind, L::Count::ONE, true)?,
            }
        }
    }
    if let Some(together) = together {
        together.finish(game.state, game.table)?;
    }
    for player in players.in_seat_order() {
        let kinds = kinds::<L>(game.state.player_counters(player).map(|(kind, _)| kind))?;
        for &kind in kinds.as_slice() {
            let kind = CounterKind::ALL[usize::from(kind)];
            counters::give_player_counters(game, player, kind, L::Count::ONE)?;
        }
    }
    Ok(Outcome::acted_on(game.state, permanents))
}

/// The kinds of counter of `of`, kept apart from the state that holds them, each as its
/// place in [`CounterKind::ALL`].
fn kinds<L: Layout>(of: impl Iterator<Item = CounterKind>) -> Result<L::Queue<u8, KINDS>, Full> {
    let mut kinds: L::Queue<u8, KINDS> = Default::default();
    for kind in of {
        kinds.push(kind as u8)?;
    }
    Ok(kinds)
}

/// Asks the controller for the permanents and players to proliferate onto, one pick at a
/// time: the end first, then each player with a counter in seat order, then each permanent
/// with a counter, interchangeable ones as one option (§7.2).
fn choose<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
) -> Result<(Bitboard<L::Slot>, PlayerSet), Stop> {
    let controller = resolution.controller();
    let candidates = game
        .state
        .permanents()
        .slots()
        .filter(|slot| game.state.counters(slot).iter().next().is_some());
    let players = game
        .state
        .players()
        .filter(|player| game.state.player_counters(player).next().is_some());
    let (mut chosen, mut chosen_players) = (Bitboard::EMPTY, PlayerSet::NOBODY);
    loop {
        let unchosen = players.filter(|player| !chosen_players.contains(player));
        let list = options(game, unchosen, candidates & !chosen)?;
        if list.len() == 1 {
            break;
        }
        let prompt = Prompt::new(Purpose::Proliferate);
        let d = Decision::options(controller, DecisionKind::ChooseUpTo, list, prompt);
        let answer = resolution.answer(game, &d)?;
        match d.candidates.option(answer) {
            Some(Opt::Player(player)) => chosen_players.insert(player),
            Some(Opt::Object(slot)) => {
                chosen.insert(crate::zones::tokens::stack::split_one(game.state, slot)?);
            }
            _ => break,
        }
    }
    Ok((chosen, chosen_players))
}

/// The options of one pick: the end, then `players` by seat, then `permanents`.
fn options<L: Layout>(
    game: &Game<'_, L>,
    players: PlayerSet,
    permanents: Bitboard<L::Slot>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut list: L::Queue<Opt<L>, OPTIONS> = Default::default();
    list.push(Opt::Done)?;
    for player in players.in_seat_order() {
        list.push(Opt::Player(player))?;
    }
    let left = crate::engine::collapse(game.state, permanents);
    Candidates::<L>::extend_options(&mut list, left, |out, slot| out.push(Opt::Object(slot)))?;
    Ok(list)
}
