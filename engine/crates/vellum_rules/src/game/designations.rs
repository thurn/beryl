//! The monarch, the initiative, and the city’s blessing. The
//! initiative makes its holder venture into Undercity (`game::dungeon`).
//!
//! Their triggered abilities are those of the definitions the game table indexes for them
//! (`vellum_kernel`'s `GameTable::designation_card`), which trigger matching fires for each
//! designation's holder (`stack::trigger`).
//!
//! Implements: CR 702.131a, CR 702.131b, CR 726.1, CR 726.2, CR 727.1, CR 727.2, CR 727.5

use vellum_card::{Keywords, PlayerDesignation, Players, Zone};

use crate::bitboard::Bitboard;
use crate::continuous::layers;
use crate::stack::trigger;

use crate::PlayerSet;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::State;
use crate::table::{Capability, GameTable};

/// `player` takes `designation`: they become the monarch or take the initiative, from
/// whoever held it, and what waits for a player to take it triggers, even if they already
/// held it.
///
/// [CR 726.1](https://yawgatog.com/resources/magic-rules/#R7261): "There is no monarch in a
/// game until an effect instructs a player to become the monarch."
///
/// [CR 727.5](https://yawgatog.com/resources/magic-rules/#R7275): "If the player who
/// currently has the initiative is instructed to take the initiative, this causes the last
/// triggered ability in 727.2 to trigger but does not create a second initiative
/// designation."
#[cold]
#[inline(never)]
pub fn take<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    designation: PlayerDesignation,
) -> Result<(), Full> {
    debug_assert!(game.table.can(Capability::PlayerMarks));
    if let Some(e) = game.state.take_designation(player, designation) {
        game.settle(e)?;
    }
    Ok(())
}

/// [`Effect::TakeDesignation`](vellum_card::Effect::TakeDesignation): "[player] becomes the
/// monarch", "[player] takes the initiative". Of several players, each in turn order, so the
/// last holds it ([CR 727.1](https://yawgatog.com/resources/magic-rules/#R7271)): "There is
/// no initiative in a game until an effect instructs a player to take the initiative." A
/// designation is no object the instructions after can name, so the outcome is nothing.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    designation: PlayerDesignation,
) -> Result<Outcome<L>, Full> {
    for player in run.in_turn_order(players) {
        take(run.game(), player, designation)?;
    }
    Ok(Outcome::NOTHING)
}

/// Whether there is a player among `players` and every one holds `designation`.
pub(crate) fn hold<L: Layout>(
    s: &State<L>,
    players: PlayerSet,
    designation: PlayerDesignation,
) -> bool {
    !players.is_empty()
        && players
            .in_seat_order()
            .all(|p| s.holds_designation(p, designation))
}

/// Checks permanent ascend after a change that may have affected the battlefield.
#[inline]
pub(crate) fn check_permanents<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    if t.can(Capability::Ascend) {
        check_ascend(s, t, sink)?;
    }
    Ok(())
}

/// [CR 702.131b](https://yawgatog.com/resources/magic-rules/#R702131b):
/// "Any time you control ten or more permanents and you don’t have the city’s blessing, you
/// get the city’s blessing for the rest of the game." The layers have applied, so this reads
/// effective controllers and abilities. Stacked tokens each count as a permanent.
#[cold]
#[inline(never)]
pub(crate) fn check_ascend<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let designation = PlayerDesignation::CitysBlessing;
    if s.all_hold(designation) {
        return Ok(());
    }
    let battlefield = s.in_zone(Zone::Battlefield);
    if !s.has_stacks() && battlefield.count() < 10 {
        return Ok(());
    }
    // With the blessing, a continuous effect may let the other player ascend too.
    loop {
        let eligible = s.players().filter(|p| {
            if s.holds_designation(p, designation) {
                return false;
            }
            let controlled = controlled(s, battlefield, p);
            s.count_objects(controlled) >= 10
                && controlled.any(|slot| s.derived(slot).keywords.contains(Keywords::ASCEND))
        });
        if eligible.is_empty() {
            return Ok(());
        }
        grant_blessing(s, t, sink, eligible)?;
    }
}

/// [CR 702.131a](https://yawgatog.com/resources/magic-rules/#R702131a):
/// "If you control ten or more permanents and you don’t have the city’s blessing, you get
/// the city’s blessing for the rest of the game." The spell checks as it resolves.
#[cold]
#[inline(never)]
pub(crate) fn check_spell_ascend<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
) -> Result<(), Full> {
    let battlefield = s.in_zone(Zone::Battlefield);
    if !s.holds_designation(player, PlayerDesignation::CitysBlessing)
        && (s.has_stacks() || battlefield.count() >= 10)
        && s.count_objects(controlled(s, battlefield, player)) >= 10
    {
        grant_blessing(s, t, sink, PlayerSet::only(player))?;
        check_permanents(s, t, sink)?;
    }
    Ok(())
}

fn controlled<L: Layout>(
    s: &State<L>,
    battlefield: Bitboard<L::Slot>,
    player: Seat,
) -> Bitboard<L::Slot> {
    battlefield.filter(|slot| s.derived(slot).controller == player)
}

/// See CR 702.131d: "After a player gets the city’s blessing, continuous effects are reapplied
/// before the game checks to see if the game state or preceding events have matched any
/// trigger conditions."
fn grant_blessing<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    players: PlayerSet,
) -> Result<(), Full> {
    let mut events = [None, None];
    for (event, player) in events.iter_mut().zip(players.in_seat_order()) {
        *event = s.take_designation(player, PlayerDesignation::CitysBlessing);
    }
    layers::refresh(s, t, sink)?;
    for event in events.into_iter().flatten() {
        trigger::match_event(s, t, &event)?;
        sink.push(event);
    }
    Ok(())
}

/// The players in `leaving` lose a game that ends as they do: each designation one of them
/// holds passes on as they leave (`vellum_kernel`'s `State::designations_leave`), and the sink
/// hears who took it. A game with no designation held writes nothing. The game is over, so
/// nothing is left to trigger on the events.
pub(crate) fn leave<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>, leaving: PlayerSet) {
    for e in s.designations_leave(leaving).into_iter().flatten() {
        sink.push(e);
    }
}

/// `player` leaves a game that goes on without them (`game::leave`): each designation they
/// hold passes on, as [`leave`] passes it, and what waits for a player to take it triggers
/// for the player who does.
#[cold]
#[inline(never)]
pub(crate) fn pass_on<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
) -> Result<(), Full> {
    for e in s
        .designations_leave(PlayerSet::only(player))
        .into_iter()
        .flatten()
    {
        trigger::match_event(s, t, &e)?;
        sink.push(e);
    }
    Ok(())
}

/// The definition of `designation`'s abilities, as a state of layout `L` stores it, if the
/// game has it and a player holds the designation: its holder, who controls its abilities
/// ([CR 726.2](https://yawgatog.com/resources/magic-rules/#R7262)): "These triggered
/// abilities have no source and are controlled by the player who was the monarch at the
/// time the abilities triggered." The initiative's are held the same way
/// ([CR 727.2](https://yawgatog.com/resources/magic-rules/#R7272)): "These triggered
/// abilities have no source and are controlled by the player who had the initiative at the
/// time the abilities triggered."
#[inline]
pub(crate) fn held<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    designation: PlayerDesignation,
) -> Option<(Seat, L::Card)> {
    Some((
        s.holder(designation)?,
        t.designation_card::<L>(designation)?,
    ))
}
