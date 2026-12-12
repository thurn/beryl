//! The features `value-test`'s models read: what the deciding player can see of a position,
//! from its `Observation` alone.

use std::collections::{BTreeMap, BTreeSet};

use vellum_engine::card::Types;
use vellum_engine::{GameTable, LargeCardIx, Layout, Observation, Seat, Zone, ZoneKey};

/// How many features describe one player.
const PER_PLAYER: usize = 11;

/// How many features each distinct card of the decks has: its count in the decider's hand,
/// on each player's battlefield and in each graveyard.
const PER_CARD: usize = 5;

/// The columns of the feature vectors of games on several tables.
pub struct Columns {
    /// Each distinct card of any table's decks, by name, and its card column. Games play
    /// different decks, so a column belongs to a card's name and not to its game index.
    card: BTreeMap<&'static str, usize>,
    cards: usize,
}

impl Columns {
    /// The columns for `tables`: one block per distinct card of the decks of any of them.
    pub fn new<'a>(tables: impl IntoIterator<Item = &'a GameTable>) -> Columns {
        let mut names = BTreeSet::new();
        for t in tables {
            for seat in [Seat::P0, Seat::P1] {
                for c in t.deck::<LargeCardIx>(seat) {
                    names.insert(t.def(c).name);
                }
            }
        }
        let card: BTreeMap<&'static str, usize> =
            names.into_iter().enumerate().map(|(i, n)| (n, i)).collect();
        let cards = card.len();
        Columns { card, cards }
    }

    /// How many features there are.
    pub fn len(&self) -> usize {
        2 + 2 * PER_PLAYER + PER_CARD * self.cards
    }

    /// Whether there are none, which never happens.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The features of the position `obs`, of a game on table `t`, shows its viewer, the decider: the turn number,
    /// whether the decider is the active player, eleven counts for the decider and then the
    /// opponent, and the card counts.
    pub fn read<L: Layout>(&self, t: &GameTable, obs: Observation<'_, L>) -> Vec<f64> {
        let me = obs.viewer();
        // Games here are two-player: the opponent is the seat that is not the decider.
        let them = [Seat::P0, Seat::P1]
            .into_iter()
            .find(|&p| p != me)
            .unwrap_or(me);
        let mut f = vec![0.0; self.len()];
        f[0] = f64::from(obs.turn().number());
        f[1] = f64::from(u8::from(obs.turn().active() == me));
        let cards = 2 + 2 * PER_PLAYER;
        let mut count = |block: usize, card: Option<L::Card>| {
            let column = card.and_then(|c| self.card.get(t.def(c).name).copied());
            if let Some(column) = column {
                f[cards + PER_CARD * column + block] += 1.0;
            }
        };
        let hand = obs.zone(ZoneKey::Of(me, Zone::Hand));
        for slot in hand.sorted(|s| s) {
            count(0, obs.card(slot));
        }
        for &slot in obs.battlefield() {
            let block = if obs.controller(slot) == me { 1 } else { 2 };
            count(block, obs.card(slot));
        }
        for (block, p) in [(3, me), (4, them)] {
            for &slot in obs.graveyard(p) {
                count(block, obs.card(slot));
            }
        }
        for (i, p) in [me, them].into_iter().enumerate() {
            let at = 2 + PER_PLAYER * i;
            f[at..at + PER_PLAYER].copy_from_slice(&player(obs, p));
        }
        f
    }
}

/// Player `p`'s eleven counts: life, cards in hand, library size, lands, untapped lands,
/// graveyard size, creatures, their total power and toughness, planeswalkers and their total
/// loyalty.
fn player<L: Layout>(obs: Observation<'_, L>, p: Seat) -> [f64; PER_PLAYER] {
    use vellum_engine::{Number as _, UnsignedNumber as _};
    let mut f = [0.0; PER_PLAYER];
    f[0] = obs.player(p).life().to_i64() as f64;
    f[1] = f64::from(obs.zone(ZoneKey::Of(p, Zone::Hand)).count());
    f[2] = obs.library(p).len() as f64;
    f[5] = obs.graveyard(p).len() as f64;
    for &slot in obs.battlefield() {
        if obs.controller(slot) != p {
            continue;
        }
        let d = obs.derived(slot);
        let o = obs.object(slot);
        if d.types.intersects(Types::LAND) {
            f[3] += 1.0;
            f[4] += f64::from(u8::from(!o.is_tapped()));
        }
        if d.types.intersects(Types::CREATURE) {
            f[6] += 1.0;
            f[7] += d.power.to_i64() as f64;
            f[8] += d.toughness.to_i64() as f64;
        }
        if d.types.intersects(Types::PLANESWALKER) {
            f[9] += 1.0;
            f[10] += o.counters().loyalty.to_u64() as f64;
        }
    }
    f
}
