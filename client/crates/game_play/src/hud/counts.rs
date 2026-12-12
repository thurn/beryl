//! The totals that playback updates and the HUD displays: life, mana, player
//! counters and the number of items on the stack (docs/vellum-3d.md, "Effects"
//! and "Floats").
//!
//! The verb writes each `Count` as a `CountChange` at the start of its step, and the
//! show applies the change to its `Counts` when the script's clock reaches it. As a
//! script ends, `Counts` takes the numbers of the view it leads to. So a total changes
//! as its step begins, not when the view that holds it arrives.

use std::rc::Rc;

use vellum_protocol::protocol::{Combat, ManaPool, NamedCounter, PlayerView, Side, Step};

use game_table::table::MAX_SIDES;

/// A number a `count` step sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Count {
    Life(Side, i64),
    Pool(Side, ManaPool),
    Counters(Side, CounterRow),
    Stack(u64, usize),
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
    /// Whether the player's orb shows a combat damage badge (`incoming`).
    pub incoming: bool,
}

/// HUD counts at the current playback time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Each seated player's numbers, the viewer's first, and how many players are seated.
    players: Option<([PlayerCounts; MAX_SIDES], u8)>,
    /// Total logical items on the stack, summing batched `StackItem::count()` values, including
    /// the ability or spell waiting for a decision during resolution.
    pub stack: u64,
    /// Number of visual stack entries (cards and ability plates), for `Table::stack_bounds`.
    pub stack_items: usize,
}

impl Counts {
    /// `side`'s numbers, once the table shows a view.
    #[must_use]
    pub fn player(&self, side: Side) -> Option<&PlayerCounts> {
        let (players, seats) = self.players.as_ref()?;
        players[..usize::from(*seats)].get(index(side))
    }

    /// Each seated player's side, once the table shows a view, the viewer's first.
    pub fn sides(&self) -> impl Iterator<Item = Side> + use<> {
        let seats = self.players.as_ref().map_or(0, |(_, seats)| *seats);
        (0..seats).map(Side::new)
    }

    /// Prepares the values a script leaves on the table.
    #[must_use]
    pub fn from_view(view: &PlayerView) -> Self {
        let mut stack = 0_u64;
        let mut stack_items = 0_usize;
        for item in view.stack_with_resolving() {
            stack = stack.saturating_add(item.count());
            stack_items += 1;
        }
        Self {
            stack,
            stack_items,
            players: Some({
                let mut players: [PlayerCounts; MAX_SIDES] = Default::default();
                let mut seats = 0;
                for (side, player) in view.players.sides().take(MAX_SIDES) {
                    players[index(side)] = PlayerCounts {
                        life: player.life,
                        pool: player.mana,
                        counters: counter_row(&player.named_counters),
                        change: 0,
                        incoming: incoming(view, side).is_some(),
                    };
                    seats += 1;
                }
                (players, seats)
            }),
        }
    }

    /// Takes the prepared totals at rest and keeps the last life change, whose effect may
    /// outlast its script.
    pub fn take_rest(&mut self, rest: &Self) {
        let mut next = rest.clone();
        if let (Some((was, _)), Some((now, _))) = (&self.players, &mut next.players) {
            for (was, now) in was.iter().zip(now) {
                now.change = was.change;
            }
        }
        *self = next;
    }

    /// Applies one change a `count` step wrote.
    pub fn apply(&mut self, change: &CountChange) {
        if let Some((players, _)) = &mut self.players {
            match &change.count {
                Count::Life(side, life) => {
                    let player = &mut players[index(*side)];
                    player.change = life.saturating_sub(player.life);
                    player.life = *life;
                }
                Count::Pool(side, mana) => players[index(*side)].pool = *mana,
                Count::Counters(side, row) => players[index(*side)].counters.clone_from(row),
                Count::Stack(depth, items) => {
                    self.stack = *depth;
                    self.stack_items = *items;
                }
            }
        }
    }
}

/// The index of `side` in pairs that put the viewer first.
pub const fn index(side: Side) -> usize {
    side.index()
}

/// The combat damage `side` stands to take from the creatures attacking them that `view` shows
/// unblocked, or `None` outside the declare attackers and declare blockers steps or if none
/// attacks them, as the web's `incoming` (`ui/src/game/combat.ts`) counts it.
///
/// [CR 510.1b]: "An unblocked creature assigns its combat damage to the player, planeswalker,
/// or battle it's attacking." A blocked creature deals the player none, and each unblocked one
/// deals its power once. An attacker whose attack is still being declared
/// (`pending_attackers`) is not counted yet.
///
/// [CR 510.1b]: https://yawgatog.com/resources/magic-rules/#R5101b
#[must_use]
pub fn incoming(view: &PlayerView, side: Side) -> Option<i64> {
    if !matches!(
        view.turn.step,
        Step::DeclareAttackers | Step::DeclareBlockers
    ) {
        return None;
    }
    let pending = view.pending_attackers.as_deref().unwrap_or_default();
    let mut total = None;
    for object in &view.objects {
        let Some(Combat::Attacking {
            planeswalker: None,
            target_departed,
            blocked,
        }) = &object.combat
        else {
            continue;
        };
        if *target_departed == Some(true)
            || pending.contains(&object.slot)
            || object.controller == side
        {
            continue;
        }
        let power = if *blocked {
            0
        } else {
            let per_attacker = object.pt.as_ref().map_or(0, |pt| pt.power.max(0));
            let copies = i64::try_from(object.count.max(1)).unwrap_or(i64::MAX);
            per_attacker.saturating_mul(copies)
        };
        total = Some(total.unwrap_or(0i64).saturating_add(power));
    }
    total
}
