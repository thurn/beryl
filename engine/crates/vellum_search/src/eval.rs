//! A generic board evaluation: the chance each player wins a position, from what each player
//! has, read off card data and the card values of a [`crate::Knowledge`] tier, never card
//! names. Each player still in the game gets a linear score of their [`Features`], with
//! weights fitted by `vellum_cli eval-fit` on seeded games, and the chances are the softmax of
//! those scores. For two players that is the logistic function of the difference between the
//! two scores, which is how the weights were fitted.
//!
//! Search keeps one value per seat ([`Values`], the max-n rule): each player is assumed to
//! play for their own chance of winning, so a node adds the value of the player who moves
//! there. A finished game scores by the same rule ([`outcome_values`]).
//!
//! It reads a full state: a determinization's or the true one. Search calls it at a leaf,
//! where the state is a world it sampled, so reading hands there is no cheating.

use vellum_engine::Layout;
use vellum_engine::card::Types;
use vellum_engine::state::CounterKind;
use vellum_engine::{Format, Outcome, PlayerSet, Seat, State, Zone, ZoneKey};

use crate::values::CardValues;

/// What one player has, as the evaluation counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Features(pub [f64; FEATURES]);

/// How many features there are.
pub const FEATURES: usize = 8;

/// The features' names, in order, for a fit's report.
pub const NAMES: [&str; FEATURES] = [
    "life",
    "cards in hand",
    "hand value",
    "lands",
    "permanent value",
    "creature power",
    "loyalty",
    "library short",
];

/// The fitted weights, per unit of each feature's difference, first seat less second:
/// `vellum_cli eval-fit --games 6000 --seed 1`, 2026-11-06, over 145k positions of the frozen
/// expert against greedy and of greedy against itself in the cb8d5d5f mirror, each turn's
/// first decision labeled with the winner. Held out (every fifth game): log loss 0.539
/// against a coin's 0.693, 70.6% of winners called.
pub const WEIGHTS: [f64; FEATURES] = [
    0.0239, 0.1790, 0.0013, 0.1502, 0.0021, 0.0607, 0.1465, -0.3084,
];

/// A library this short or shorter starts to count against its owner: a player who must
/// draw from an empty one loses
/// ([CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b)).
const LIBRARY_SHORT: usize = 5;

/// Player `p`'s features in `s`, a game of `format`.
pub fn features<L: Layout>(s: &State<L>, format: Format, values: &CardValues, p: Seat) -> Features {
    use vellum_engine::{Number as _, UnsignedNumber as _};
    let mut f = [0.0; FEATURES];
    f[0] = life(s, format, p).clamp(-10, 40) as f64;
    let hand = s.zone(ZoneKey::Of(p, Zone::Hand));
    f[1] = f64::from(hand.count());
    f[2] = hand.sum(|slot| f64::from(values.of(s.definition(slot).key()).value));
    for &slot in s.battlefield() {
        if s.controller(slot) != p {
            continue;
        }
        let d = s.derived(slot);
        let mult = s.multiplicity(slot) as f64;
        if d.types.intersects(Types::LAND) {
            f[3] += mult;
            continue;
        }
        f[4] += mult * f64::from(values.of(s.definition(slot).key()).value);
        if d.types.intersects(Types::CREATURE) {
            f[5] += mult * d.power.to_i64().max(0) as f64;
        }
        if d.types.intersects(Types::PLANESWALKER) {
            f[6] += mult * s.object(slot).counters().loyalty.to_u64() as f64;
        }
    }
    // In the shared-deck format both players read the one library, so the feature is the same
    // for both and its difference, which is all `logit` weighs, is zero: who decks there is
    // decided by the turn order of the draws (`crate::decking`), not by the library's length.
    f[7] = LIBRARY_SHORT.saturating_sub(s.library(p).len()) as f64;
    Features(f)
}

/// Player `p`'s life as the evaluation counts it: with poison counters, no more than twice the
/// poison counters left before `format`'s number of them loses the game
/// ([CR 704.5c](https://yawgatog.com/resources/magic-rules/#R7045c)): "If a player has ten or
/// more poison counters, that player loses the game." A position where nobody has a counter
/// reads one length.
fn life<L: Layout>(s: &State<L>, format: Format, p: Seat) -> i64 {
    use vellum_engine::Number as _;
    let life = s.player(p).life().to_i64();
    if !s.has_player_counters() {
        return life;
    }
    poisoned_life(s, format, p, life)
}

/// [`life`] for a position where some player has a counter.
#[cold]
#[inline(never)]
fn poisoned_life<L: Layout>(s: &State<L>, format: Format, p: Seat, life: i64) -> i64 {
    use vellum_engine::Number as _;
    let poison = s.player_counters_of(p, CounterKind::Poison).to_i64();
    if poison == 0 {
        return life;
    }
    let left = i64::from(format.losses().poison) - poison;
    life.min(2 * left)
}

/// One value per seat, indexed by [`Seat::index`]: each player's chance of winning, or their
/// reward from a finished game. A seat nobody sits in, and a player who has left the game,
/// has 0.
pub type Values = [f64; Seat::MAX];

/// The weighted difference of the first two seats' features, first seat less second: the
/// log-odds the first seat wins a game of two.
pub fn logit<L: Layout>(
    s: &State<L>,
    format: Format,
    values: &CardValues,
    weights: &[f64; FEATURES],
) -> f64 {
    let [a, b] = [Seat::P0, Seat::P1].map(|p| features(s, format, values, p).0);
    a.iter()
        .zip(&b)
        .zip(weights)
        .map(|((x, y), w)| w * (x - y))
        .sum()
}

/// A player's linear score, `weights · features`: the softmax over the players still in the
/// game turns these into chances.
pub fn linear(features: &Features, weights: &[f64; FEATURES]) -> f64 {
    features.0.iter().zip(weights).map(|(x, w)| w * x).sum()
}

/// The softmax of `scores` over `players`: `exp(z_p) / Σ exp(z_q)` for each player `p` in
/// `players`, and 0 for every other seat. For two players it is the logistic function of the
/// difference between their scores.
pub fn softmax(scores: &Values, players: PlayerSet) -> Values {
    let mut out = [0.0; Seat::MAX];
    // Subtracting the largest score keeps every exponent at most 0, so none overflows.
    let top = players
        .in_seat_order()
        .map(|p| scores[p.index()])
        .fold(f64::NEG_INFINITY, f64::max);
    let mut total = 0.0;
    for p in players.in_seat_order() {
        let e = crate::portable::exp(scores[p.index()] - top);
        out[p.index()] = e;
        total += e;
    }
    for p in players.in_seat_order() {
        out[p.index()] /= total;
    }
    out
}

/// The chance each player wins `s`, a game of `format`.
pub fn evaluate<L: Layout>(s: &State<L>, format: Format, values: &CardValues) -> Values {
    let players = s.players();
    if first_two(players) {
        // A game of two takes the logistic function of the difference, which the softmax
        // equals (`softmax`), so that every two-player search scores to the last bit as it did
        // before games seated more players.
        return pair(sigmoid(logit(s, format, values, &WEIGHTS)));
    }
    evaluate_many(s, format, values, players)
}

/// [`evaluate`] for a game of other players than the first two seats.
#[cold]
#[inline(never)]
fn evaluate_many<L: Layout>(
    s: &State<L>,
    format: Format,
    values: &CardValues,
    players: PlayerSet,
) -> Values {
    let mut scores = [0.0; Seat::MAX];
    for p in players.in_seat_order() {
        scores[p.index()] = linear(&features(s, format, values, p), &WEIGHTS);
    }
    softmax(&scores, players)
}

/// Each player's reward from a game that ended in `outcome` with `players` still in it: 1 for
/// the winner and 0 for everyone else; for a draw or a stall, an even share for each player
/// still in the game and 0 for those who left. For two players that is 1, 0 and 0.5.
pub fn outcome_values(outcome: Outcome, players: PlayerSet) -> Values {
    match outcome {
        Outcome::Win(winner) => {
            let mut out = [0.0; Seat::MAX];
            out[winner.index()] = 1.0;
            out
        }
        Outcome::Draw | Outcome::Stalled(_) => even(players),
    }
}

/// An even share of 1 for each of `players`, and 0 for every other seat.
pub fn even(players: PlayerSet) -> Values {
    let share = 1.0 / f64::from(players.count().max(1));
    let mut out = [0.0; Seat::MAX];
    for p in players.in_seat_order() {
        out[p.index()] = share;
    }
    out
}

/// The values of a game of the first two seats in which the first wins with chance `p0`.
pub fn pair(p0: f64) -> Values {
    let mut out = [0.0; Seat::MAX];
    out[0] = p0;
    out[1] = 1.0 - p0;
    out
}

/// Whether `players` are the first two seats and nobody else: a game of two, which search
/// scores from the first seat's chance alone ([`pair`]).
#[inline]
pub fn first_two(players: PlayerSet) -> bool {
    players.count() == 2 && players.contains(Seat::P0) && players.contains(Seat::P1)
}

pub fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + crate::portable::exp(-x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sigmoid_is_a_probability() {
        assert!((sigmoid(0.0) - 0.5).abs() < 1e-12);
        assert!(sigmoid(10.0) > 0.99 && sigmoid(-10.0) < 0.01);
    }
}
