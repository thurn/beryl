//! Seating: who was dealt into a game and who has left it, which [`crate::State::players`] and
//! [`crate::State::seated`] read.
//!
//! Implements: none. Records the seats of a game for the rules of leaving it.

use std::hash::{Hash, Hasher};

use crate::ids::{Seat, SlotId};
use crate::layout::{Item, Layout};
use crate::player_set::PlayerSet;

/// A layout's record of the seats of a game ([`crate::Layout::Seating`]): who was dealt in,
/// and who of them has left the game since.
pub trait Seating: Item + Copy + Default {
    /// The record of a game dealt to the first `seats` seats, none of whom has left.
    fn dealt(seats: u8) -> Self;

    /// Everyone dealt into the game, those who have left included.
    fn seated(self) -> PlayerSet;

    /// The players who have left the game.
    fn left(self) -> PlayerSet;

    /// Records that `player` has left the game.
    fn leave(&mut self, player: Seat);

    /// The player after `player` in turn order among those still in the game
    /// ([`crate::State::next_player`]), or `None` if nobody is.
    #[inline]
    fn next(self, player: Seat) -> Option<Seat> {
        let mut players = self.seated();
        for gone in self.left().in_seat_order() {
            players.remove(gone);
        }
        players.after(player)
    }

    /// The members of `players` in turn order from `first`
    /// ([`crate::State::players_in_turn_order_from`]).
    #[inline]
    fn in_turn_order(players: PlayerSet, first: Seat) -> impl Iterator<Item = Seat> + Clone {
        players.in_turn_order(first)
    }
}

/// [`crate::Small`]'s seating: two players, both always in the game. A game of two ends the
/// moment either player leaves it, so nobody is ever recorded as having left.
impl Seating for () {
    #[inline]
    fn dealt(seats: u8) {
        debug_assert_eq!(seats, 2, "Small seats two players");
    }

    #[inline]
    fn seated(self) -> PlayerSet {
        PlayerSet::seats(2)
    }

    #[inline]
    fn left(self) -> PlayerSet {
        PlayerSet::NOBODY
    }

    fn leave(&mut self, _player: Seat) {
        panic!("a game of two ends when a player leaves, so Small records no departure");
    }

    /// The other of the two seats, both always in the game.
    #[inline]
    fn next(self, player: Seat) -> Option<Seat> {
        Some(Seat::ALL[player.index() ^ 1])
    }

    /// `first`, then the other of the two seats, as many as are in `players`.
    #[inline]
    fn in_turn_order(players: PlayerSet, first: Seat) -> impl Iterator<Item = Seat> + Clone {
        [first, Seat::ALL[first.index() ^ 1]]
            .into_iter()
            .filter(move |&player| players.contains(player))
    }
}

/// [`crate::Large`]'s seating: the players dealt in, and those of them who have left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LargeSeating {
    seated: PlayerSet,
    left: PlayerSet,
}

/// Two players, as [`crate::Small`] seats them: the seating of a game widened from it.
impl Default for LargeSeating {
    fn default() -> Self {
        LargeSeating::dealt(2)
    }
}

/// Nothing for the seating of a game of two in which nobody has left, so such a game hashes
/// as it did before games kept their seating.
impl Hash for LargeSeating {
    fn hash<H: Hasher>(&self, h: &mut H) {
        if *self != LargeSeating::default() {
            self.seated.hash(h);
            self.left.hash(h);
        }
    }
}

impl Seating for LargeSeating {
    fn dealt(seats: u8) -> Self {
        assert!(
            (1..=Seat::MAX).contains(&usize::from(seats)),
            "a game seats 1 to {} players",
            Seat::MAX
        );
        LargeSeating {
            seated: PlayerSet::seats(usize::from(seats)),
            left: PlayerSet::NOBODY,
        }
    }

    #[inline]
    fn seated(self) -> PlayerSet {
        self.seated
    }

    #[inline]
    fn left(self) -> PlayerSet {
        self.left
    }

    fn leave(&mut self, player: Seat) {
        debug_assert!(self.seated.contains(player), "only a seated player leaves");
        self.left.insert(player);
    }
}

/// Feeds `h` what a slice of the entries of `table`, a table with an entry per slot, fed for
/// the slots a game of the `seated` players can use: every slot in a layout of two seats, and
/// otherwise the seated players' decks' slots and the pool's. Those of a seat nobody sits in
/// are always empty, so a game of two in [`crate::Large`] hashes the 1,024 slots it did before
/// Large seated more, and its loop check ([`crate::State::canonical_hash`]) reads no more.
#[inline]
pub(crate) fn hash_slots<L: Layout, T: Hash>(seated: PlayerSet, table: &[T], h: &mut impl Hasher) {
    if L::Slot::PLAYERS == 2 {
        table.hash(h);
        return;
    }
    let decks = seated.count() as usize * L::Slot::DECK_SLOTS;
    let (decks, pool) = (&table[..decks], &table[L::Slot::POOL..]);
    (decks.len() + pool.len()).hash(h);
    T::hash_slice(decks, h);
    T::hash_slice(pool, h);
}

/// Feeds `h` what a slice of the first entries of `table`, a table by battlefield index, fed:
/// as many as a game of the `seated` players has slots ([`hash_slots`]), past which no
/// permanent is ever listed.
#[inline]
pub(crate) fn hash_positions<L: Layout, T: Hash>(
    seated: PlayerSet,
    table: &[T],
    h: &mut impl Hasher,
) {
    if L::Slot::PLAYERS == 2 {
        table.hash(h);
        return;
    }
    let slots = seated.count() as usize * L::Slot::DECK_SLOTS + L::Slot::COUNT - L::Slot::POOL;
    table[..slots.min(table.len())].hash(h);
}

#[cfg(test)]
mod tests;
