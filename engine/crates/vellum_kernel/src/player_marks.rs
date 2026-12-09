//! The `PlayerMarks` store holds player designations, day and night, each player's speed and
//! each player’s place in a dungeon.
//!
//! Nothing is written here in a game whose table lacks [`Capability::PlayerMarks`], so an
//! ordinary game keeps it empty and hashes as it did before the store.
//!
//! Implements: CR 309.3, CR 702.131c, CR 702.131d, CR 726.3, CR 726.4, CR 727.3, CR 727.4

use std::hash::{Hash, Hasher};

use vellum_card::PlayerDesignation;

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
    place: u8,
    completed: u8,
    completed_mask: u8,
}

impl DungeonPlace {
    /// The dungeon's one-based number in the game table, or zero outside a dungeon.
    pub fn dungeon(self) -> u8 {
        self.place >> 5
    }

    /// The venture marker's zero-based room number.
    pub fn room(self) -> u8 {
        self.place & 31
    }

    /// The total number of completed dungeons, counting repeats.
    pub fn completed(self) -> u8 {
        self.completed
    }

    /// Whether the player has ever completed this dungeon.
    pub fn has_completed(self, dungeon: u8) -> bool {
        (1..=7).contains(&dungeon) && self.completed_mask & (1 << (dungeon - 1)) != 0
    }
}

/// Whether it is day or night, or neither, as it is until a permanent with
/// daybound or nightbound or an effect first makes it day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DayNight {
    #[default]
    Neither,
    Day,
    Night,
}

/// What is marked on the players and the game: the holder of each designation, day or
/// night, each player's speed and each player's place in a dungeon. Eight bytes at a table of
/// two.
///
/// - `holders`: bits 0 and 1 the monarch and bits 2 and 3 the player with the initiative (by
///   [`PlayerDesignation::index`], each 0 for nobody, 1 for the first seat and 2 for the
///   second), bit 4 whether the first seat has the city's blessing and bit 5 whether the
///   second does. Bits 6 and 7 are free.
/// - `game`: bits 0 and 1 day or night ([`DayNight`], written only in a game with
///   [`Capability::DayNight`]), bits 2 to 4 the first seat's speed and bits 5 to 7 the
///   second seat's (from 0 to 4, written only in a game with [`Capability::Speed`]).
/// - `dungeons`: each player's place in a dungeon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlayerMarks {
    holders: u8,
    game: u8,
    dungeons: PerSeat<DungeonPlace>,
}

/// Nothing while it is empty, as it is in every game with no card that gives a designation,
/// so such a game hashes as it did before the store. The city's blessing is hashed only
/// while a player has it, and day, night and speed only while one is set, so a game without
/// them hashes as it did before they were kept.
impl Hash for PlayerMarks {
    fn hash<H: Hasher>(&self, h: &mut H) {
        if !self.is_empty() {
            [
                self.holder(PlayerDesignation::Monarch),
                self.holder(PlayerDesignation::Initiative),
            ]
            .hash(h);
            let blessed = self.citys_blessing();
            if !blessed.is_empty() {
                blessed.hash(h);
            }
            self.dungeons.hash(h);
            if self.game != 0 {
                self.game.hash(h);
            }
        }
    }
}

impl PlayerMarks {
    const BLESSING_SHIFT: u8 = 4;
    const DAY_NIGHT_MASK: u8 = 0b11;
    const SPEED_SHIFT: u8 = 2;
    const SPEED_BITS: u8 = 3;
    const SPEED_MASK: u8 = (1 << Self::SPEED_BITS) - 1;

    pub(crate) fn holder(self, designation: PlayerDesignation) -> Option<Seat> {
        let shift = 2 * designation.index();
        match (self.holders >> shift) & 3 {
            1 => Some(Seat::P0),
            2 => Some(Seat::P1),
            _ => None,
        }
    }

    pub(crate) fn set_holder(&mut self, designation: PlayerDesignation, holder: Option<Seat>) {
        debug_assert!(designation.is_exclusive());
        let shift = 2 * designation.index();
        let value = match holder {
            None => 0,
            Some(Seat::P0) => 1,
            Some(Seat::P1) => 2,
        };
        self.holders = (self.holders & !(3 << shift)) | (value << shift);
    }

    fn blessing_bit(player: Seat) -> u8 {
        1 << (Self::BLESSING_SHIFT + player.get())
    }

    /// The players who have the city's blessing.
    fn citys_blessing(self) -> PlayerSet {
        let mut blessed = PlayerSet::default();
        for player in Seat::BOTH {
            if self.holders & Self::blessing_bit(player) != 0 {
                blessed.insert(player);
            }
        }
        blessed
    }

    pub(crate) fn bless(&mut self, player: Seat) {
        self.holders |= Self::blessing_bit(player);
    }

    fn unbless(&mut self, player: Seat) {
        self.holders &= !Self::blessing_bit(player);
    }

    /// Whether it is day or night, or neither.
    pub(crate) fn day_night(self) -> DayNight {
        match self.game & Self::DAY_NIGHT_MASK {
            1 => DayNight::Day,
            2 => DayNight::Night,
            _ => DayNight::Neither,
        }
    }

    /// Makes it day or night, or neither.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no rule of day and night is implemented yet")
    )]
    pub(crate) fn set_day_night(&mut self, day_night: DayNight) {
        let value = match day_night {
            DayNight::Neither => 0,
            DayNight::Day => 1,
            DayNight::Night => 2,
        };
        self.game = (self.game & !Self::DAY_NIGHT_MASK) | value;
    }

    fn speed_shift(player: Seat) -> u8 {
        Self::SPEED_SHIFT + Self::SPEED_BITS * player.get()
    }

    /// `player`'s speed, from 0 (they have none) to 4.
    pub(crate) fn speed(self, player: Seat) -> u8 {
        (self.game >> Self::speed_shift(player)) & Self::SPEED_MASK
    }

    /// Sets `player`'s speed, from 0 to 4.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "no rule of speed is implemented yet")
    )]
    pub(crate) fn set_speed(&mut self, player: Seat, speed: u8) {
        debug_assert!(speed <= 4, "a speed is at most 4");
        let shift = Self::speed_shift(player);
        self.game =
            (self.game & !(Self::SPEED_MASK << shift)) | ((speed & Self::SPEED_MASK) << shift);
    }

    /// The `holders` and `game` bytes, for the test that pins their layout.
    #[cfg(test)]
    pub(crate) fn bytes(self) -> [u8; 2] {
        [self.holders, self.game]
    }

    /// Whether nothing is held: what every game without the capability keeps.
    #[inline]
    pub(crate) fn is_empty(self) -> bool {
        self == PlayerMarks::default()
    }

    /// Its invariants: empty in a game whose table lacks the capability, no place in a
    /// dungeon in a game with none, neither day nor night in a game with no card of day and
    /// night, and no speed in a game with no card that gives one.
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
        )?;
        check(
            t.can(Capability::DayNight) || self.day_night() == DayNight::Neither,
            "day or night in a game with no card of day and night",
            None,
        )?;
        check(
            t.can(Capability::Speed) || Seat::BOTH.iter().all(|&p| self.speed(p) == 0),
            "a speed in a game with no card that gives one",
            None,
        )
    }
}

impl<L: Layout> State<L> {
    /// The player who holds `designation`, if any: the monarch, or the player who has the
    /// initiative.
    #[inline]
    pub fn holder(&self, designation: PlayerDesignation) -> Option<Seat> {
        self.player_marks.holder(designation)
    }

    /// Whether this player has the designation, including those multiple players can have.
    #[inline]
    pub fn holds_designation(&self, player: Seat, designation: PlayerDesignation) -> bool {
        match designation {
            PlayerDesignation::CitysBlessing => self.player_marks.citys_blessing().contains(player),
            PlayerDesignation::Monarch | PlayerDesignation::Initiative => {
                self.holder(designation) == Some(player)
            }
        }
    }

    /// Whether every player in the game has the designation.
    #[inline]
    pub fn all_hold(&self, designation: PlayerDesignation) -> bool {
        match designation {
            PlayerDesignation::CitysBlessing => {
                self.player_marks.citys_blessing() == self.players()
            }
            PlayerDesignation::Monarch | PlayerDesignation::Initiative => self
                .players()
                .sole()
                .is_some_and(|player| self.holds_designation(player, designation)),
        }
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
        assert!(
            (1..=7).contains(&dungeon),
            "dungeon number fits in three bits"
        );
        debug_assert_eq!(place.dungeon(), 0, "one dungeon at a time");
        place.place = dungeon << 5;
    }

    /// `player` moves their venture marker onto the room `room` of their dungeon, by its place
    /// among the dungeon's rooms.
    #[cold]
    #[inline(never)]
    pub fn move_venture_marker(&mut self, player: Seat, room: u8) {
        let place = &mut self.player_marks.dungeons[player.index()];
        debug_assert_ne!(place.dungeon(), 0, "a venture marker on a dungeon");
        assert!(room < 32, "room number fits in five bits");
        place.place = (place.place & !31) | room;
    }

    /// `player`'s dungeon leaves the game, and they have completed one more dungeon. A count
    /// past what a byte holds is [`Full`], though no game completes 255 dungeons: each takes
    /// at least four ventures.
    #[cold]
    #[inline(never)]
    pub fn complete_dungeon(&mut self, player: Seat) -> Result<(), Full> {
        let place = &mut self.player_marks.dungeons[player.index()];
        let dungeon = place.dungeon();
        debug_assert_ne!(dungeon, 0, "a dungeon to complete");
        place.completed = place.completed.checked_add(1).ok_or(Full::here())?;
        place.completed_mask |= 1 << (dungeon - 1);
        place.place = 0;
        Ok(())
    }

    /// A player takes an exclusive designation even if they already held it. They receive
    /// the city’s blessing only once ([CR 702.131c](https://yawgatog.com/resources/magic-rules/#R702131c)):
    /// "Any number of players may have the city’s blessing at the same time."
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
    pub fn take_designation(
        &mut self,
        player: Seat,
        designation: PlayerDesignation,
    ) -> Option<Event<L>> {
        if designation.is_exclusive() {
            self.player_marks.set_holder(designation, Some(player));
        } else {
            if self.holds_designation(player, designation) {
                return None;
            }
            self.player_marks.bless(player);
            // CR 702.131d: "After a player gets the city's blessing, continuous effects are reapplied".
            self.flags.derived_dirty = true;
        }
        Some(Event::DesignationTaken {
            player,
            designation,
        })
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
        for player in leaving.in_seat_order() {
            self.player_marks.unbless(player);
        }
        PlayerDesignation::ALL.map(|designation| {
            if !designation.is_exclusive()
                || !self
                    .holder(designation)
                    .is_some_and(|p| leaving.contains(p))
            {
                return None;
            }
            self.player_marks.set_holder(designation, heir);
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
        assert_eq!(size_of::<DungeonPlace>(), 3);
    }

    /// Each field keeps what was written to it and leaves the others as they were.
    #[test]
    fn every_field_round_trips() {
        let mut marks = PlayerMarks::default();
        marks.set_holder(PlayerDesignation::Monarch, Some(Seat::P1));
        marks.set_holder(PlayerDesignation::Initiative, Some(Seat::P0));
        marks.bless(Seat::P1);
        marks.set_day_night(DayNight::Night);
        marks.set_speed(Seat::P0, 4);
        marks.set_speed(Seat::P1, 3);
        marks.dungeons[Seat::P0.index()].place = 2 << 5;
        assert_eq!(marks.holder(PlayerDesignation::Monarch), Some(Seat::P1));
        assert_eq!(marks.holder(PlayerDesignation::Initiative), Some(Seat::P0));
        assert_eq!(marks.citys_blessing(), PlayerSet::only(Seat::P1));
        assert_eq!(marks.day_night(), DayNight::Night);
        assert_eq!((marks.speed(Seat::P0), marks.speed(Seat::P1)), (4, 3));
        assert_eq!(marks.dungeons[Seat::P0.index()].dungeon(), 2);

        marks.set_holder(PlayerDesignation::Monarch, None);
        marks.unbless(Seat::P1);
        marks.bless(Seat::P0);
        marks.set_day_night(DayNight::Day);
        marks.set_speed(Seat::P0, 1);
        assert_eq!(marks.holder(PlayerDesignation::Monarch), None);
        assert_eq!(marks.holder(PlayerDesignation::Initiative), Some(Seat::P0));
        assert_eq!(marks.citys_blessing(), PlayerSet::only(Seat::P0));
        assert_eq!(marks.day_night(), DayNight::Day);
        assert_eq!((marks.speed(Seat::P0), marks.speed(Seat::P1)), (1, 3));

        marks.set_holder(PlayerDesignation::Initiative, None);
        marks.unbless(Seat::P0);
        marks.set_day_night(DayNight::Neither);
        marks.set_speed(Seat::P0, 0);
        marks.set_speed(Seat::P1, 0);
        marks.dungeons[Seat::P0.index()] = DungeonPlace::default();
        assert!(marks.is_empty());
    }

    /// A store with no day, night or speed hashes as it did before they were kept: the
    /// designations, the city's blessing while someone has it, and the dungeons.
    #[test]
    fn a_store_without_game_marks_hashes_as_before() {
        use std::collections::hash_map::DefaultHasher;
        let mut marks = PlayerMarks::default();
        marks.set_holder(PlayerDesignation::Monarch, Some(Seat::P0));
        let mut h = DefaultHasher::new();
        marks.hash(&mut h);
        let mut old = DefaultHasher::new();
        [Some(Seat::P0), None].hash(&mut old);
        marks.dungeons.hash(&mut old);
        assert_eq!(h.finish(), old.finish());
    }
}
