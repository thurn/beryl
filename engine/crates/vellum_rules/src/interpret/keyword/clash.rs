//! Clash ([CR 701.30]).
//!
//! [CR 701.30]: https://yawgatog.com/resources/magic-rules/#R70130

use vellum_card::{Players, Prompt, Purpose, prompt};

use crate::actions::reveal::reveal;
use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::decision::{Decision, DecisionKind, Opt};
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::{Layout, Queue};
use crate::replacement::event::Event;
use crate::zone::Place;
use crate::zones::library::put_into;

/// [`KeywordEffect::Clash`](vellum_card::KeywordEffect::Clash) ([CR 701.30a]): "To clash, a
/// player reveals the top card of their library. That player may then put that card on the
/// bottom of their library."
///
/// The ability's controller clashes with one of `opponent`, chosen by them where there is more
/// than one ([CR 701.30b]): "“Clash with an opponent” means “Choose an opponent. You and that
/// opponent each clash.”" Both reveal their top cards at once, then each, in APNAP order,
/// chooses whether their card stays on top ([`Purpose::TopOrBottom`], a yes for the top), and
/// then the cards go to the bottom together ([CR 701.30c]): "Each clashing player reveals the
/// top card of their library at the same time. Then those players decide in APNAP order (see
/// rule 101.4) where to put those cards, then those cards move at the same time."
///
/// The controller wins ([CR 701.30d]): "A player wins a clash if that player revealed a card
/// with a higher mana value than all other cards revealed in that clash." A player with an
/// empty library reveals nothing, so any card the other reveals is higher. The outcome did
/// something when the controller won, which [`vellum_card::Condition::WonClash`] reads.
///
/// [CR 701.30a]: https://yawgatog.com/resources/magic-rules/#R70130a
/// [CR 701.30b]: https://yawgatog.com/resources/magic-rules/#R70130b
/// [CR 701.30c]: https://yawgatog.com/resources/magic-rules/#R70130c
/// [CR 701.30d]: https://yawgatog.com/resources/magic-rules/#R70130d
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    opponent: Players,
) -> Result<Outcome<L>, Stop> {
    let you = run.you();
    let Some(opponent) = choose_opponent(run, you, opponent)? else {
        return Ok(Outcome::NOTHING);
    };
    let clashing = run
        .state()
        .players_in_turn_order(crate::PlayerSet::of([you, opponent]));
    // Each clashing player's revealed card, the controller's first.
    let mut revealed: [(Seat, Option<L::Slot>); 2] = [(you, None), (opponent, None)];
    for entry in &mut revealed {
        let top = run.state().library(entry.0).last().copied();
        if let Some(slot) = top {
            reveal(run.game(), entry.0, slot);
        }
        entry.1 = top;
    }
    let mut bottom = Bitboard::EMPTY;
    let top_or_bottom =
        Prompt::new(Purpose::TopOrBottom).places(prompt::Place::Top, prompt::Place::Bottom);
    for player in clashing {
        let Some(slot) = revealed.iter().find(|r| r.0 == player).and_then(|r| r.1) else {
            continue;
        };
        let (game, resolution) = run.resolving();
        let top = choices::yes_no(
            game,
            resolution,
            player,
            top_or_bottom,
            Bitboard::single(slot),
        )?;
        game.sink.note(Event::TopOrBottom { player, top });
        if !top {
            bottom.insert(slot);
        }
    }
    for (owner, slot) in revealed {
        if let Some(slot) = slot
            && bottom.contains(slot)
        {
            let game = run.game();
            let card = game.state.object_ref(slot);
            put_into(game, owner, card, Place::Bottom)?;
        }
    }
    let game = run.game();
    let value = |slot: Option<L::Slot>| slot.map(|slot| game.state.mana_value(game.table, slot));
    let won = match (value(revealed[0].1), value(revealed[1].1)) {
        (Some(mine), Some(theirs)) => mine > theirs,
        (Some(_), None) => true,
        (None, _) => false,
    };
    Ok(Outcome::of(Bitboard::EMPTY, u32::from(won))?)
}

/// The opponent the controller clashes with: the only one of `opponents`, or the one the
/// controller chooses among several (CR 701.30b). None when there is no opponent.
fn choose_opponent<L: Layout>(
    run: &mut Run<'_, '_, L>,
    you: Seat,
    opponents: Players,
) -> Result<Option<Seat>, Stop> {
    let mut them = run.in_turn_order(opponents).filter(|&player| player != you);
    match (them.next(), them.clone().next()) {
        (None, _) => Ok(None),
        (Some(only), None) => Ok(Some(only)),
        (Some(first), Some(_)) => Ok(Some(ask_opponent(run, you, first, them)?)),
    }
}

/// Asks the controller which of several opponents to clash with.
#[cold]
#[inline(never)]
fn ask_opponent<L: Layout>(
    run: &mut Run<'_, '_, L>,
    you: Seat,
    first: Seat,
    rest: impl Iterator<Item = Seat>,
) -> Result<Seat, Stop> {
    let mut list: L::Queue<Opt<L>, { crate::decision::OPTIONS }> = Default::default();
    for player in std::iter::once(first).chain(rest) {
        list.push(Opt::Player(player))?;
    }
    let (game, resolution) = run.resolving();
    let prompt = Prompt::new(Purpose::Choose).most(1);
    let d = Decision::options(you, DecisionKind::ChooseObject, list, prompt);
    let answer = resolution.answer(game, &d)?;
    match d.candidates.option(answer) {
        Some(Opt::Player(player)) => Ok(player),
        _ => Ok(first),
    }
}
