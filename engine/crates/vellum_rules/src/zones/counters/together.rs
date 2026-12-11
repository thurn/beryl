//! Counters one instruction puts on several permanents, in a game with an ability that
//! listens for counters put. Each placement is matched as it happens, except by the "one or
//! more counters are put on [permanents]" abilities, which see all of them once the
//! instruction is done and trigger once (see CR 603.2c).
//!
//! Implements: none. Puts counters as its parent module does (CR 122.6).

use vellum_card::{Amount, Objects};
use vellum_kernel::reference::Permanent;

use crate::continuous::layers;
use crate::fixed::Full;
use crate::game::Game;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Event, EventKind};
use crate::stack::trigger::{self, Placement};
use crate::state::{CounterKind, State};
use crate::table::GameTable;

/// The most placements one instruction makes in `Small`; one more makes the game continue in
/// `Large`.
const MOST: usize = 32;

/// Whether the game has an ability that listens for counters put, so that an instruction
/// putting counters on several permanents puts them together ([`Together`]).
#[inline]
pub(crate) fn listened(t: &GameTable) -> bool {
    t.listens_anywhere().hears(EventKind::CountersPut)
}

/// The placements of one instruction so far.
pub(crate) struct Together<L: Layout> {
    placed: L::Queue<Option<Placement<L>>, MOST>,
}

impl<L: Layout> Together<L> {
    pub(crate) fn new() -> Self {
        Self {
            placed: Default::default(),
        }
    }

    /// Puts `amount` counters of `kind` on `object` by an effect, as [`super::add`] does, and
    /// matches the placement against every listener but those [`Self::finish`] matches.
    pub(crate) fn add(
        &mut self,
        game: &mut Game<'_, L>,
        object: Permanent<L>,
        kind: CounterKind,
        amount: L::Count,
    ) -> Result<(), Full> {
        let Some(e) = super::place(game, object, kind, amount, true, false)? else {
            return Ok(());
        };
        if game.state.is_derived_stale() {
            layers::refresh_stale(game.state, game.table, game.sink)?;
            crate::game::designations::check_permanents(game.state, game.table, game.sink)?;
        }
        self.matched(game.state, game.table, &e)?;
        game.sink.push(e);
        Ok(())
    }

    /// Matches `e`, counters put on a permanent, against every listener but those
    /// [`Self::finish`] matches, and keeps the placement for them.
    pub(crate) fn matched(
        &mut self,
        s: &mut State<L>,
        t: &GameTable,
        e: &Event<L>,
    ) -> Result<(), Full> {
        if let &Event::CountersAdded {
            object,
            kind,
            amount,
            ..
        } = e
        {
            self.placed.push(Some((object, kind, amount)))?;
        }
        trigger::match_apart(s, t, e)
    }

    /// Matches the "one or more" abilities about several permanents against every placement.
    pub(crate) fn finish(self, s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
        trigger::match_batched_counters(s, t, self.placed.as_slice())
    }
}

/// [`super::add_instruction`] with its counters put together.
#[cold]
#[inline(never)]
pub(super) fn add_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    let mut together = Together::new();
    let outcome = super::change(run, objects, kind, count, |game, object, kind, n| {
        together.add(game, object, kind, n)
    })?;
    let game = run.game();
    together.finish(game.state, game.table)?;
    Ok(outcome)
}

/// [`super::double`] with its counters put together.
#[cold]
#[inline(never)]
pub(super) fn double<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
) -> Result<Outcome<L>, Full> {
    let mut together = Together::new();
    let outcome = super::double_with(run, objects, kind, |game, object, kind, n| {
        together.add(game, object, kind, n)
    })?;
    let game = run.game();
    together.finish(game.state, game.table)?;
    Ok(outcome)
}
