//! Paying a cost with counters on the payer.
//!
//! Implements: CR 107.14

use beryl_kernel::Number as _;

use crate::card::CostPart;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::{Event, Sink};
use crate::state::{CounterKind, State};
use crate::table::{Capability, GameTable};

/// Whether the player can cover the parts payable in this kind of counter.
/// Each part draws on the same supply (see CR 118.3: "A player can't pay a cost without
/// having the necessary resources to pay it fully.").
#[cold]
#[inline(never)]
pub(crate) fn counter_parts_fit<'a, L: Layout, I: Iterator<Item = &'a CostPart>>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    kind: CounterKind,
    parts: impl FnOnce() -> I,
) -> bool {
    let total = parts()
        .filter_map(|part| {
            if let CostPart::PayCounters(k, n) = *part
                && k == kind
            {
                Some(u32::from(n))
            } else {
                None
            }
        })
        .sum();
    counter_payment_fits(s, t, player, kind, total)
}

/// Whether the player has enough counters of a kind to pay the entire cost (see CR 118.3).
#[cold]
#[inline(never)]
pub(crate) fn counter_payment_fits<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    kind: CounterKind,
    count: u32,
) -> bool {
    count == 0
        || (t.can(Capability::PlayerCounters)
            && s.player_counters_of(player, kind).to_i64() >= i64::from(count))
}

/// Pays the cost from the payer's supply.
/// In [CR 107.14], "To pay {E}, a player removes one energy counter from themselves."
///
/// [CR 107.14]: https://yawgatog.com/resources/magic-rules/#R10714
#[cold]
#[inline(never)]
pub(crate) fn pay_player_counters<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    player: Seat,
    kind: CounterKind,
    count: u8,
) {
    pay_player_counter_count(s, sink, player, kind, L::Count::from(count));
}

/// Pays `count` counters of `kind` from the payer's supply, as [`pay_player_counters`] does,
/// for a count the player chose that may be beyond a `u8` in `Large`.
#[cold]
#[inline(never)]
pub(crate) fn pay_player_counter_count<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    player: Seat,
    kind: CounterKind,
    count: L::Count,
) {
    if !count.is_zero() {
        s.remove_player_counters(player, kind, count);
        let count = s.player_counters_of(player, kind);
        sink.note(Event::PlayerCounters {
            player,
            kind,
            count,
        });
    }
}

/// The amounts a player with `available` counters may choose to pay: every number from 0 to
/// `available` while there are at most [`EVERY_AMOUNT_UP_TO`] of them (more than `Small`'s
/// option list holds, so `Small` moves to `Large` first). Beyond that, a `Large` game offers
/// 0 to 32, each power of two below `available`, and `available` itself, so that an
/// enormous supply does not list every number.
pub(crate) fn counter_amounts<L: Layout>(available: L::Count) -> impl Iterator<Item = L::Count> {
    let top = u64::try_from(available.to_i64()).unwrap_or(0);
    let every = top <= EVERY_AMOUNT_UP_TO;
    let low = if every { 0..=top } else { 0..=32 };
    let powers = (6..64)
        .map(|bit| 1u64 << bit)
        .take_while(move |&n| !every && n < top);
    let last = (!every).then_some(top);
    low.chain(powers)
        .chain(last)
        .filter_map(|n| L::Count::try_from_u64(n))
}

/// The most counters [`counter_amounts`] lists one by one.
const EVERY_AMOUNT_UP_TO: u64 = 128;
