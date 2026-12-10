//! Starting a fixture from a board: a scripted agent plays every seat, in the layout the
//! board's setup needs (a Commander table is only held by `Large`) and for any number of seats.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vellum_engine::GameTable;
use vellum_engine::State;
use vellum_scenario::{Failure, Scenario, Slots, with_layout};
use vellum_search::GameAgent;
use vellum_session::{Deal, HandOver, Prepared, Seat, SessionId, Sessions, StopsSetting};

use crate::Catalog;
use crate::boards::{Scripted, Shared};

/// What starting a board's session needs besides the table and the state, which
/// [`with_layout`] supplies in whichever layout the setup fits.
pub(super) struct Start<'a> {
    pub board: &'static Scenario,
    pub sessions: &'a Sessions,
    pub human: Seat,
    pub progress: &'a Shared,
    /// Whether the fixture's clicks take the human's seat over at its stop.
    pub clicks: bool,
    pub at_stop: &'a Arc<AtomicBool>,
    pub stops: StopsSetting,
    pub guard: crate::panics::Guard,
}

/// Starts `board`'s game in `start.sessions`, with a scripted agent in each seat but the
/// human's and the human's own script standing in for them. The first of those agents owns
/// the guard.
pub(super) fn start_board(
    catalog: &'static Catalog,
    start: Start<'_>,
) -> Result<SessionId, String> {
    with_layout(
        catalog.cards,
        start.board,
        Slots::Dealt,
        start,
        launch::<vellum_engine::Small>,
        launch::<vellum_engine::Large>,
    )
    .map_err(|failure: Failure| failure.to_string())?
}

fn launch<L: Deal + Send + 'static>(
    table: GameTable,
    state: State<L>,
    start: Start<'_>,
) -> Result<Result<SessionId, String>, Failure> {
    Ok(launch_game(table, state, start))
}

fn launch_game<L: Deal + Send + 'static>(
    table: GameTable,
    state: State<L>,
    start: Start<'_>,
) -> Result<SessionId, String> {
    let Start {
        board,
        sessions,
        human,
        progress,
        clicks,
        at_stop,
        stops,
        guard,
    } = start;
    let scripted = |seat: Seat| Scripted::new(board, seat, &table, Arc::clone(progress));
    let mut guard = Some(guard);
    let mut agents: Vec<(Seat, Box<dyn GameAgent + Send>)> = Vec::new();
    for seat in (0..board.setup.seats).map(|i| Seat::ALL[usize::from(i)]) {
        if seat == human {
            continue;
        }
        let agent = scripted(seat)?;
        let agent = match guard.take() {
            Some(guard) => agent.guarded(guard),
            None => agent,
        };
        agents.push((seat, Box::new(agent)));
    }
    let stand_in = Box::new(scripted(human)?);
    // Its clicks are the human's answers from the stop on.
    let stopped = Arc::clone(at_stop);
    let hand_over = clicks.then(|| Box::new(move || stopped.load(Ordering::SeqCst)) as HandOver);
    sessions
        .start_prepared(Prepared {
            agents,
            stand_in,
            scripted: true,
            hand_over,
            table,
            state,
            human,
            stops,
        })
        .map_err(|e| e.to_string())
}
