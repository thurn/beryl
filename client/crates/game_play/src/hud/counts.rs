//! The totals that playback updates and the HUD displays: life, mana, player
//! counters and the number of items on the stack (docs/beryl-3d.md, "Effects"
//! and "Floats").
//!
//! The verb writes each `Count` as a `CountChange` at the start of its step, and the
//! show applies the change to its `Counts` when the script's clock reaches it. As a
//! script ends, `Counts` takes the numbers of the view it leads to. So a total changes
//! as its step begins, not when the view that holds it arrives.

use std::rc::Rc;

use beryl_protocol::protocol::{ManaPool, NamedCounter, PlayerView, Side};

/// A number a `count` step sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Count {
    Life(Side, i64),
    Pool(Side, ManaPool),
    Counters(Side, CounterRow),
    Stack(usize),
}

/// Counters prepared during script compilation or update handling. Sharing the row lets a
/// playback frame change which counters it shows without allocating.
pub type CounterRow = Option<Rc<[NamedCounter<i64>]>>;

/// Shares a nonempty row of counters with playback.
pub fn counter_row(counters: &[NamedCounter<i64>]) -> CounterRow {
    (!counters.is_empty()).then(|| Rc::from(counters))
}

/// A number set at `at` on the script's clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountChange {
    pub count: Count,
    pub at: u64,
    /// The number of the step that wrote it.
    pub step: usize,
}

/// One player's numbers as the table shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerCounts {
    pub life: i64,
    pub pool: ManaPool,
    pub counters: CounterRow,
    /// How much the last change to `life` changed it by, which a `loss` or `gain` shows.
    pub change: i64,
}

/// HUD counts at the current playback time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    players: Option<[PlayerCounts; 2]>,
    /// Includes the ability or spell waiting for a decision during resolution.
    pub stack: usize,
}

impl Counts {
    /// `side`'s numbers, once the table shows a view.
    #[must_use]
    pub fn player(&self, side: Side) -> Option<&PlayerCounts> {
        Some(&self.players.as_ref()?[index(side)])
    }

    /// Prepares the values a script leaves on the table.
    #[must_use]
    pub fn from_view(view: &PlayerView) -> Self {
        Self {
            stack: view.stack_with_resolving().count(),
            players: Some(
                [&view.players.you, &view.players.opponent].map(|player| PlayerCounts {
                    life: player.life,
                    pool: player.mana,
                    counters: counter_row(&player.named_counters),
                    change: 0,
                }),
            ),
        }
    }

    /// Takes the prepared totals at rest and keeps the last life change, whose effect may
    /// outlast its script.
    pub fn take_rest(&mut self, rest: &Self) {
        let mut next = rest.clone();
        if let (Some(was), Some(now)) = (&self.players, &mut next.players) {
            for (was, now) in was.iter().zip(now) {
                now.change = was.change;
            }
        }
        *self = next;
    }

    /// Applies one change a `count` step wrote.
    pub fn apply(&mut self, change: &CountChange) {
        if let Some(players) = &mut self.players {
            match &change.count {
                Count::Life(side, life) => {
                    let player = &mut players[index(*side)];
                    player.change = *life - player.life;
                    player.life = *life;
                }
                Count::Pool(side, mana) => players[index(*side)].pool = *mana,
                Count::Counters(side, row) => players[index(*side)].counters.clone_from(row),
                Count::Stack(depth) => self.stack = *depth,
            }
        }
    }
}

/// The index of `side` in pairs that put the viewer first.
pub const fn index(side: Side) -> usize {
    match side {
        Side::You => 0,
        Side::Opponent => 1,
    }
}
