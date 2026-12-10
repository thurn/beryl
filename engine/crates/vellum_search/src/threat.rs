//! How threatening each opponent is, for a game of more than two players: the AI attacks the
//! opponent it can kill, or else the most threatening one, and aims harmful effects at that
//! one. A game of two has one opponent, who is always the answer, and pays for nothing here.

use vellum_engine::{Layout, Observation, Seat, Zone, ZoneKey};

use crate::values::CardValues;

/// The commander damage a player's commander has dealt `me` at which that player threatens
/// to win against `me` with one more hit: 21 loses the game (see CR 903.10a).
const COMMANDER_DANGER: u8 = 15;

/// How threatening `p` is to `me`: the sum of the card values of the permanents `p`
/// controls, plus half a point a card in `p`'s hand, plus a tenth of a point a point of `p`'s
/// life, plus 5 if one of `p`'s commanders has dealt `me` 15 or more combat damage. An object
/// `me` cannot identify is worth 0.
#[must_use]
pub fn threat<L: Layout>(values: &CardValues, obs: Observation<'_, L>, me: Seat, p: Seat) -> f64 {
    use vellum_engine::Number as _;
    let board: f64 = obs
        .battlefield()
        .iter()
        .filter(|&&slot| obs.controller(slot) == p)
        .filter_map(|&slot| obs.card(slot))
        .map(|card| f64::from(values.get(card).value))
        .sum();
    let hand = f64::from(obs.zone(ZoneKey::Of(p, Zone::Hand)).count());
    let life = obs.player(p).life().to_i64() as f64;
    let shown = obs.shown();
    let commander = shown.has_commanders()
        && shown
            .commanders_of(p)
            .any(|c| obs.commander_damage(me, c) >= COMMANDER_DANGER);
    board + 0.5 * hand + life / 10.0 + if commander { 5.0 } else { 0.0 }
}

/// The opponent of `me` with the highest [`threat`]; of opponents who tie, the first in turn
/// order after `me`. With one opponent, that opponent, read without weighing anything. `me`
/// itself when nobody else is left.
#[must_use]
pub fn leader<L: Layout>(values: &CardValues, obs: Observation<'_, L>, me: Seat) -> Seat {
    let shown = obs.shown();
    let opponents = shown.opponents_of(me);
    if let Some(sole) = opponents.sole() {
        return sole;
    }
    leader_of_several(values, obs, me)
}

#[cold]
#[inline(never)]
fn leader_of_several<L: Layout>(values: &CardValues, obs: Observation<'_, L>, me: Seat) -> Seat {
    let shown = obs.shown();
    let mut best = (me, f64::NEG_INFINITY);
    for p in shown.players_in_turn_order_from(me, shown.opponents_of(me)) {
        let score = threat(values, obs, me, p);
        // Strictly greater, so the first of a tie in turn order keeps the lead.
        if score > best.1 {
            best = (p, score);
        }
    }
    best.0
}
