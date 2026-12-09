//! Surveil (see [CR 701.25](https://yawgatog.com/resources/magic-rules/#R70125)).
//!
//! Implements: CR 701.25a, CR 701.25c, CR 701.25d

use vellum_card::prompt::Place;
use vellum_card::{Amount, Players, Zone};

use super::scry::order_on_top;
use crate::bitboard::Bitboard;
use crate::card::{Part, Prompt, Purpose, Stop};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::{Layout, Number};
use crate::replacement::event::{Event, Reason};
use crate::resolution::Resolution;
use crate::{zones, zones::library};

/// When a player surveils ([CR 701.25a](https://yawgatog.com/resources/magic-rules/#R70125a)):
/// "To 'surveil N' means to look at the top N cards of your library, then put any number of
/// them into your graveyard and the rest on top of your library in any order."
/// Returns the cards that went to the graveyard.
fn surveil<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    count: u32,
) -> Result<Bitboard<L::Slot>, Stop> {
    // CR 701.25c: "If a player is instructed to surveil 0, no surveil event occurs."
    if count == 0 {
        return Ok(Bitboard::EMPTY);
    }
    let looked = library::top(game.state, player, count);
    let prompt = Prompt::new(Purpose::Surveil)
        .count(u16::try_from(looked.count()).unwrap_or(u16::MAX))
        .places(Place::Graveyard, Place::Top);
    game.state.look(game.sink, player, looked);
    let mut left = looked;
    while !left.is_empty() {
        let pick = prompt
            .most(u16::try_from(left.count()).unwrap_or(u16::MAX))
            .part(Part::First);
        let Some(slot) = choices::pick_or_end(game, resolution, player, left, pick)? else {
            break;
        };
        left.remove(slot);
    }
    let selected = looked & !left;
    zones::move_all_by(game, player, selected, Zone::Graveyard, Reason::Effect)?;
    let buried = selected.filter(|slot| game.state.object(slot).zone() == Zone::Graveyard);
    let top = order_on_top(game, resolution, player, left, prompt)?;
    // CR 701.25d: "An ability that triggers whenever a player surveils triggers after the
    // process described in rule 701.25a is complete, even if some or all of those actions
    // were impossible."
    let graveyard = L::Count::try_from_i64(i64::from(buried.count())).ok_or(Full::here())?;
    game.sink.note(Event::Surveil {
        player,
        top,
        graveyard,
    });
    Ok(buried)
}

/// [`Effect::Surveil`]: "[Player] surveils [count]." Later instructions can refer to the cards
/// put into the graveyard this way.
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    let mut buried = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        buried |= surveil(game, resolution, player, count)?;
    }
    Ok(Outcome::acted_on(run.state(), buried))
}
