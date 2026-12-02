//! The designations a player can have: becoming the monarch and taking the initiative, and
//! venturing into Undercity, which the initiative makes a player do.
//!
//! Their triggered abilities are those of the definitions the game table indexes for them
//! (`beryl_kernel`'s `GameTable::designation_card`), which trigger matching fires for each
//! designation's holder (`stack::trigger`).
//!
//! Implements: CR 726.1, CR 726.2, CR 727.1, CR 727.2, CR 727.5

use beryl_card::{PlayerDesignation, Players};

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
    let e = game.state.take_designation(player, designation);
    game.settle(e)
}

/// [`Effect::TakeDesignation`](beryl_card::Effect::TakeDesignation): "[player] becomes the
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

/// [`Effect::VentureIntoUndercity`](beryl_card::Effect::VentureIntoUndercity): "[player]
/// ventures into Undercity", which the initiative's abilities say
/// ([CR 727.2](https://yawgatog.com/resources/magic-rules/#R7272)): "There are three
/// inherent triggered abilities associated with having the initiative." A game keeps no
/// dungeon yet, so venturing does nothing.
pub(crate) fn venture_instruction<L: Layout>(_players: Players) -> Outcome<L> {
    Outcome::NOTHING
}

/// Whether there is a player among `players` and every one holds `designation`.
pub(crate) fn hold<L: Layout>(
    s: &State<L>,
    players: PlayerSet,
    designation: PlayerDesignation,
) -> bool {
    let holder = s.holder(designation);
    let mut each = players.in_seat_order().peekable();
    each.peek().is_some() && each.all(|p| holder == Some(p))
}

/// The players in `leaving` leave the game as they lose it: each designation one of them
/// holds passes on as they leave (`beryl_kernel`'s `State::designations_leave`), and the sink
/// hears who took it. A game with no designation held writes nothing.
///
/// A player leaves only as the game ends (`sba`), so nothing is left to trigger on the events.
pub(crate) fn leave<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>, leaving: PlayerSet) {
    for e in s.designations_leave(leaving).into_iter().flatten() {
        sink.push(e);
    }
}

/// The definition of `designation`'s abilities, as a state of layout `L` stores it, if the
/// game has it and a player holds the designation: its holder, who controls its abilities
/// ([CR 726.2](https://yawgatog.com/resources/magic-rules/#R7262)): "These triggered
/// abilities have no source and are controlled by the player who was the monarch at the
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
