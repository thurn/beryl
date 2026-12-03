//! The `PlayerMarks` store: who holds each designation a player can have (the monarch and the
//! initiative), and where each player is in a dungeon.
//!
//! Nothing is written here in a game whose table lacks [`Capability::PlayerMarks`], so an
//! ordinary game keeps it empty and hashes as it did before the store.
//!
//! Implements: CR 309.3, CR 726.3, CR 726.4, CR 727.3, CR 727.4

use std::hash::{Hash, Hasher};

use beryl_card::PlayerDesignation;

use crate::event::Event;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::invariants::{Violation, check};
use crate::layout::{Layout, PerSeat};
use crate::player_set::PlayerSet;
use crate::state::State;
use crate::table::{Capability, GameTable};

/// Where a player is in a dungeon: written by the rules of venturing, and empty until a game
/// keeps dungeons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DungeonPlace {
    /// One more than the index of the dungeon the player has in the command zone among the
    /// game's dungeon definitions, or 0 with none.
    pub dungeon: u8,
    /// The room the player's venture marker is on, by its place among the dungeon's rooms.
    pub room: u8,
    /// How many dungeons the player has completed.
    pub completed: u8,
}

/// The holder of each designation, by [`PlayerDesignation::index`], and each player's place in
/// a dungeon. Eight bytes at a table of two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlayerMarks {
    holders: [Option<Seat>; PlayerDesignation::ALL.len()],
    dungeons: PerSeat<DungeonPlace>,
}

/// Nothing while it is empty, as it is in every game with no card that gives a designation,
/// so such a game hashes as it did before the store.
impl Hash for PlayerMarks {
    fn hash<H: Hasher>(&self, h: &mut H) {
        if !self.is_empty() {
            self.holders.hash(h);
            self.dungeons.hash(h);
        }
    }
}

impl PlayerMarks {
    /// Whether nothing is held: what every game without the capability keeps.
    #[inline]
    pub(crate) fn is_empty(self) -> bool {
        self == PlayerMarks::default()
    }

    /// Its invariants: empty in a game whose table lacks the capability, and no place in a
    /// dungeon in a game with none.
    pub(crate) fn check(self, t: &GameTable) -> Result<(), Violation> {
        check(
            self.is_empty() || t.can(Capability::PlayerMarks),
            "a player designation in a game with no card that gives one",
            None,
        )?;
        check(
            t.can(Capability::Dungeons)
                || self.dungeons.iter().all(|p| *p == DungeonPlace::default()),
            "a place in a dungeon in a game with no dungeon card",
            None,
        )
    }
}

impl<L: Layout> State<L> {
    /// The player who holds `designation`, if any: the monarch, or the player who has the
    /// initiative.
    #[inline]
    pub fn holder(&self, designation: PlayerDesignation) -> Option<Seat> {
        self.player_marks.holders[designation.index()]
    }

    /// Where `player` is in a dungeon.
    #[inline]
    pub fn dungeon_place(&self, player: Seat) -> DungeonPlace {
        self.player_marks.dungeons[player.index()]
    }

    /// `player` brings dungeon number `dungeon` (from 1, `GameTable::dungeon`) into the
    /// command zone, with their venture marker on its topmost room, the first. They have no
    /// dungeon there ([CR 309.3]): "A player can own only one dungeon card in the command
    /// zone at a time, and they can't bring a dungeon card into the game if a dungeon card
    /// they own is in the command zone."
    ///
    /// [CR 309.3]: https://yawgatog.com/resources/magic-rules/#R3093
    #[cold]
    #[inline(never)]
    pub fn enter_dungeon(&mut self, player: Seat, dungeon: u8) {
        let place = &mut self.player_marks.dungeons[player.index()];
        debug_assert!(place.dungeon == 0 && dungeon != 0, "one dungeon at a time");
        place.dungeon = dungeon;
        place.room = 0;
    }

    /// `player` moves their venture marker onto the room `room` of their dungeon, by its place
    /// among the dungeon's rooms.
    #[cold]
    #[inline(never)]
    pub fn move_venture_marker(&mut self, player: Seat, room: u8) {
        let place = &mut self.player_marks.dungeons[player.index()];
        debug_assert!(place.dungeon != 0, "a venture marker on a dungeon");
        place.room = room;
    }

    /// `player`'s dungeon leaves the game, and they have completed one more dungeon. A count
    /// past what a byte holds is [`Full`], though no game completes 255 dungeons: each takes
    /// at least four ventures.
    #[cold]
    #[inline(never)]
    pub fn complete_dungeon(&mut self, player: Seat) -> Result<(), Full> {
        let place = &mut self.player_marks.dungeons[player.index()];
        debug_assert!(place.dungeon != 0, "a dungeon to complete");
        *place = DungeonPlace {
            dungeon: 0,
            room: 0,
            completed: place.completed.checked_add(1).ok_or(Full::here())?,
        };
        Ok(())
    }

    /// `player` takes `designation`, from whoever held it: the event of taking it, which
    /// happens even when they already held it.
    ///
    /// [CR 726.3](https://yawgatog.com/resources/magic-rules/#R7263): "Only one player can be
    /// the monarch at a time. As a player becomes the monarch, the current monarch ceases to
    /// be the monarch."
    ///
    /// [CR 727.3](https://yawgatog.com/resources/magic-rules/#R7273): "Only one player can have
    /// the initiative at a time. As a player takes the initiative, the player who currently
    /// has the initiative ceases to have it."
    #[cold]
    #[inline(never)]
    pub fn take_designation(&mut self, player: Seat, designation: PlayerDesignation) -> Event<L> {
        self.player_marks.holders[designation.index()] = Some(player);
        Event::DesignationTaken {
            player,
            designation,
        }
    }

    /// The players in `leaving` leave the game: each designation one of them holds passes to
    /// the active player, or, if the active player is leaving too, to the next player in turn
    /// order who stays. With nobody left, nobody holds it. Returns the events of the
    /// designations taken.
    ///
    /// [CR 726.4](https://yawgatog.com/resources/magic-rules/#R7264): "If the monarch leaves
    /// the game, the active player becomes the monarch at the same time as that player leaves
    /// the game. If the active player is leaving the game or if there is no active player, the
    /// next player in turn order who can become the monarch becomes the monarch. If no player
    /// still in the game can become the monarch, the game continues with no monarch."
    ///
    /// [CR 727.4](https://yawgatog.com/resources/magic-rules/#R7274): "If the player who has
    /// the initiative leaves the game, the active player takes the initiative at the same time
    /// that player leaves the game. If the active player is leaving the game or if there is no
    /// active player, the next player in turn order takes the initiative."
    #[cold]
    #[inline(never)]
    pub fn designations_leave(
        &mut self,
        leaving: PlayerSet,
    ) -> [Option<Event<L>>; PlayerDesignation::ALL.len()] {
        let mut staying = self.players();
        for player in leaving.in_seat_order() {
            staying.remove(player);
        }
        let heir = staying.in_turn_order(self.turn.active).next();
        let holders = &mut self.player_marks.holders;
        PlayerDesignation::ALL.map(|designation| {
            let held = &mut holders[designation.index()];
            if !held.is_some_and(|p| leaving.contains(p)) {
                return None;
            }
            *held = heir;
            heir.map(|player| Event::DesignationTaken {
                player,
                designation,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_is_eight_bytes() {
        assert_eq!(size_of::<PlayerMarks>(), 8);
    }
}
