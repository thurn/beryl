//! Counters that belong to a player and persist across turns.
//!
//! In [CR 122.1], "A counter is a marker placed on an object or player". The player's
//! counters share one row per kind because "Counters with the same name or description
//! are interchangeable."
//!
//! [CR 122.1]: https://yawgatog.com/resources/magic-rules/#R1221
//!
//! Implements: CR 122.1 only

use vellum_card::CounterKind;

use crate::fit::{Misfit, fits_number, room};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::invariants::{Violation, check};
use crate::layout::{Layout, Number, Queue, Small};
use crate::relayout::{Relayout, number, queue};
use crate::state::State;
use crate::table::{Capability, GameTable};

const ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Row<L: Layout> {
    player: Seat,
    kind: CounterKind,
    count: L::Count,
}

impl<L: Layout> Default for Row<L> {
    fn default() -> Self {
        Self {
            player: Seat::P0,
            kind: CounterKind::ALL[0],
            count: L::Count::ZERO,
        }
    }
}

/// Rows ordered by seat and kind, with no row for a zero count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct PlayerCounters<L: Layout> {
    rows: L::Queue<Row<L>, ROWS>,
}

impl Copy for PlayerCounters<Small> {}

impl<L: Layout> PlayerCounters<L> {
    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn search(&self, player: Seat, kind: CounterKind) -> Result<usize, usize> {
        self.rows
            .as_slice()
            .binary_search_by_key(&(player.get(), kind as u8), |row| {
                (row.player.get(), row.kind as u8)
            })
    }

    pub(crate) fn fits<M: Layout>(&self) -> Result<(), Misfit> {
        room(
            "player counter rows",
            self.rows.len(),
            <M::Queue<Row<M>, ROWS> as Queue<_>>::CAPACITY,
        )?;
        for row in self.rows.iter() {
            fits_number::<M::Count>("player counters", row.count.to_i64())?;
        }
        Ok(())
    }

    pub(crate) fn check(&self, t: &GameTable) -> Result<(), Violation> {
        check(
            self.is_empty() || t.can(Capability::PlayerCounters),
            "player counters in a game with no card that uses them",
            None,
        )?;
        for (i, row) in self.rows.iter().enumerate() {
            check(
                row.count > L::Count::ZERO && self.search(row.player, row.kind) == Ok(i),
                "player counter rows must have a positive count and a unique, ordered key",
                None,
            )?;
        }
        Ok(())
    }
}

impl<L: Layout> Relayout for PlayerCounters<L> {
    type In<M: Layout> = PlayerCounters<M>;

    fn relayout<M: Layout>(&self) -> PlayerCounters<M> {
        PlayerCounters {
            rows: queue(self.rows.as_slice(), |row| Row {
                player: row.player,
                kind: row.kind,
                count: number(row.count),
            }),
        }
    }
}

impl<L: Layout> State<L> {
    /// How many counters of this kind the player has (CR 122.1).
    #[inline(never)]
    pub fn player_counters_of(&self, player: Seat, kind: CounterKind) -> L::Count {
        let rows = &self.player_counters;
        rows.search(player, kind)
            .map_or(L::Count::ZERO, |at| rows.rows.as_slice()[at].count)
    }

    /// Whether any player has a counter (CR 122.1): one length test, so a reader can skip
    /// its search in a game where nobody has one.
    #[inline]
    pub fn has_player_counters(&self) -> bool {
        !self.player_counters.is_empty()
    }

    /// The player's positive counter counts in kind order (CR 122.1).
    pub fn player_counters(
        &self,
        player: Seat,
    ) -> impl Iterator<Item = (CounterKind, L::Count)> + '_ {
        self.player_counters
            .rows
            .iter()
            .filter(move |row| row.player == player)
            .map(|row| (row.kind, row.count))
    }

    /// Gives the player counters of one kind (CR 122.1). If the layout has no room
    /// for the count or a new row, leaves the store unchanged.
    #[cold]
    #[inline(never)]
    pub fn add_player_counters(
        &mut self,
        player: Seat,
        kind: CounterKind,
        amount: L::Count,
    ) -> Result<(), Full> {
        if amount == L::Count::ZERO {
            return Ok(());
        }
        let store = &mut self.player_counters;
        match store.search(player, kind) {
            Ok(at) => {
                let row = &mut store.rows.as_mut_slice()[at];
                row.count = row.count.checked_add(amount).ok_or(Full::here())?;
                Ok(())
            }
            Err(at) => store.rows.insert(
                at,
                Row {
                    player,
                    kind,
                    count: amount,
                },
            ),
        }
    }

    /// Removes counters from a player who has at least this many (CR 122.1).
    #[cold]
    #[inline(never)]
    pub fn remove_player_counters(&mut self, player: Seat, kind: CounterKind, amount: L::Count) {
        if amount == L::Count::ZERO {
            return;
        }
        let store = &mut self.player_counters;
        let at = store
            .search(player, kind)
            .expect("the player has counters of this kind");
        let row = &mut store.rows.as_mut_slice()[at];
        row.count -= amount;
        if row.count == L::Count::ZERO {
            store.rows.remove(at);
        }
    }
}
