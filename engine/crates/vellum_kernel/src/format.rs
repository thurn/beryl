//! Rules that define a game's format. The rules engine applies them.
//!
//! Implements: none. The format supplies the defaults used by the rules.

use vellum_card::TurnStep;

use crate::decision::Outcome;
use crate::ids::Seat;
use crate::player_set::PlayerSet;

/// Which rules a game starts with: constructed ([`Format::CONSTRUCTED`]), the shared-deck format
/// in which both players draw from one library and share one graveyard
/// ([`Format::SHARED_DECK`]), or Commander ([`Format::COMMANDER`]).
///
/// One private byte. A getter whose answer is the same in every format returns a constant
/// and never reads it, so the compiler still resolves those rules without loading data. No
/// hot path reads the byte: whether the zones are shared is copied into the state at the
/// deal, and every other difference is read at setup, at a mulligan or when each player
/// draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format(u8);

/// Whether each player has their own library and graveyard ([`Format::zones`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneRule {
    /// Each player has their own library, hand and graveyard (see CR 400.1).
    PerPlayer,
    /// The players share one library and one graveyard, and each has their own hand.
    SharedLibraryAndGraveyard,
}

/// How cards are dealt when several players draw at the same time
/// ([`Format::simultaneous_draws`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimultaneousDraws {
    /// Each player draws from their own library (see CR 101.4).
    Together,
    /// From a shared library, one card at a time to each player in turn, starting with the
    /// active player.
    OneAtATimeFromActivePlayer,
}

/// How many seats a game of a format may have, from `min` to `max` ([`Format::seats`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatRange {
    pub min: u8,
    pub max: u8,
}

impl SeatRange {
    /// Whether a game of `seats` seats is allowed.
    pub const fn contains(self, seats: usize) -> bool {
        seats >= self.min as usize && seats <= self.max as usize
    }
}

/// How seats are grouped into sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Teams {
    None,
}

/// What the winner of the starting-player draw chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartingPlayer {
    PlayOrDraw,
}

/// How players replace their opening hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mulligan {
    London,
    /// The London mulligan, and before a player's first regular mulligan a free one: a
    /// player whose hand has fewer than two land cards or fewer than two nonland cards may
    /// reveal it and draw seven again, putting nothing on the bottom for it.
    LondonWithFreeRedraw,
}

/// Who skips the draw on their first turn ([`Format::first_draw`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstDraw {
    /// The starting player skips the draw step of their first turn, as in a game of two.
    SkippedByStartingPlayer,
    /// Nobody skips it, as in a multiplayer game.
    NobodySkips,
}

/// How a card list is used when setting up the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckRole {
    Library,
    Sideboard,
    /// The first list is the one library both players draw from, and there is no other.
    SharedLibrary,
    /// Each seat's commander (see CR 903.3), a list of one card. It starts outside the game,
    /// apart from the library.
    Commander,
}

/// The format's state-based loss conditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Losses {
    /// At or below this life total, the player loses.
    pub life: i16,
    /// Attempting to draw from an empty library causes a loss.
    pub empty_library: bool,
    /// At or above this many poison counters, the player loses.
    pub poison: u8,
    /// At or above this much combat damage dealt to a player by one commander over the game,
    /// the player loses; `None` in a format without commanders.
    pub commander_damage: Option<u8>,
}

impl Format {
    pub const CONSTRUCTED: Self = Self(0);

    /// Both players draw from one shared library and share one graveyard, by the rules
    /// Wizards of the Coast published with the format's Secret Lair deck (magic.wizards.com,
    /// 2026-03-15): "Players have a shared library and graveyard."
    pub const SHARED_DECK: Self = Self(1);

    /// Commander (see [CR 903.1]): "each deck is led by a legendary creature designated as that
    /// deck’s commander." A game seats two to six.
    ///
    /// [CR 903.1]: https://yawgatog.com/resources/magic-rules/#R9031
    pub const COMMANDER: Self = Self(2);

    /// Whether the players share a library and a graveyard. See [CR 400.1]: "Each player has
    /// their own library, hand, and graveyard." The shared-deck format changes that: "Players
    /// have a shared library and graveyard. Anything referring to 'your' graveyard or library
    /// is referencing the shared zone."
    ///
    /// [CR 400.1]: https://yawgatog.com/resources/magic-rules/#R4001
    #[inline]
    pub const fn zones(self) -> ZoneRule {
        match self.0 {
            1 => ZoneRule::SharedLibraryAndGraveyard,
            _ => ZoneRule::PerPlayer,
        }
    }

    /// How cards are dealt when players draw at the same time. See [CR 101.4]: "If multiple
    /// players would make choices and/or take actions at the same time, the active player
    /// ... makes any choices required, then the next player in turn order". The shared-deck
    /// format: "Whenever multiple players are drawing cards simultaneously, they are dealt
    /// one at a time, starting with the active player".
    ///
    /// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
    #[inline]
    pub const fn simultaneous_draws(self) -> SimultaneousDraws {
        match self.0 {
            1 => SimultaneousDraws::OneAtATimeFromActivePlayer,
            _ => SimultaneousDraws::Together,
        }
    }

    /// How many players a game may seat. A constructed or Commander game may be a multiplayer
    /// one, up to the most a game seats ([`Seat::MAX`]) (see [CR 100.1b]: "A multiplayer game
    /// is a game that begins with more than two players."). The shared-deck format is a game
    /// of two.
    ///
    /// [CR 100.1b]: https://yawgatog.com/resources/magic-rules/#R1001b
    #[inline]
    pub const fn seats(self) -> SeatRange {
        match self.0 {
            1 => SeatRange { min: 2, max: 2 },
            _ => SeatRange {
                min: 2,
                max: Seat::P5.get() + 1,
            },
        }
    }

    pub const fn teams(self) -> Teams {
        Teams::None
    }

    /// See [CR 103.4]: "Each player begins the game with a starting life total of 20."
    ///
    /// A Commander game starts at 40 (see [CR 903.7]): "each player sets their life total to
    /// 40 and draws a hand of seven cards."
    ///
    /// [CR 103.4]: https://yawgatog.com/resources/magic-rules/#R1034
    /// [CR 903.7]: https://yawgatog.com/resources/magic-rules/#R9037
    #[inline]
    pub const fn starting_life(self) -> i16 {
        match self.0 {
            2 => 40,
            _ => 20,
        }
    }

    /// See [CR 103.5]: "Each player draws a number of cards equal to their starting hand
    /// size, which is normally seven."
    ///
    /// [CR 103.5]: https://yawgatog.com/resources/magic-rules/#R1035
    #[inline]
    pub const fn opening_hand(self) -> u8 {
        7
    }

    /// The hand size to reduce to during cleanup (see [CR 514.1]), "normally seven".
    ///
    /// [CR 514.1]: https://yawgatog.com/resources/magic-rules/#R5141
    #[inline]
    pub const fn maximum_hand(self) -> u32 {
        7
    }

    /// See [CR 305.2]: "A player can normally play one land during their turn".
    ///
    /// [CR 305.2]: https://yawgatog.com/resources/magic-rules/#R3052
    #[inline]
    pub const fn lands_each_turn(self) -> u8 {
        1
    }

    /// See [CR 103.1]: "At the start of a game, the players determine which one of them
    /// will choose who takes the first turn."
    ///
    /// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
    #[inline]
    pub const fn starting_player(self) -> StartingPlayer {
        StartingPlayer::PlayOrDraw
    }

    /// See [CR 103.5]: "To take a mulligan, a player shuffles the cards in their hand back
    /// into their library, draws a new hand of cards equal to their starting hand size".
    ///
    /// The shared-deck format adds: "When taking mulligans, if a player draws a hand with
    /// less than two lands or spells, that player may reveal the hand and take a free
    /// mulligan. This no longer applies once that player has taken a regular mulligan."
    ///
    /// [CR 103.5]: https://yawgatog.com/resources/magic-rules/#R1035
    #[inline]
    pub const fn mulligan(self) -> Mulligan {
        match self.0 {
            1 => Mulligan::LondonWithFreeRedraw,
            _ => Mulligan::London,
        }
    }

    /// Who skips their first draw in a game dealt to `seats` seats, the same in every format.
    /// See [CR 103.8a]: "In a two-player game, the player who plays first skips the draw step
    /// (see rule 504, “Draw Step”) of their first turn." See [CR 103.8c]: "In all other
    /// multiplayer games, no player skips the draw step of their first turn."
    ///
    /// [CR 103.8a]: https://yawgatog.com/resources/magic-rules/#R1038a
    /// [CR 103.8c]: https://yawgatog.com/resources/magic-rules/#R1038c
    #[inline]
    pub const fn first_draw(self, seats: u8) -> FirstDraw {
        if seats > 2 {
            FirstDraw::NobodySkips
        } else {
            FirstDraw::SkippedByStartingPlayer
        }
    }

    /// Steps in order, including the optional first-strike damage step
    /// (see [CR 500.1]: "The beginning, combat, and ending phases are further broken down
    /// into steps, which proceed in order.").
    ///
    /// [CR 500.1]: https://yawgatog.com/resources/magic-rules/#R5001
    #[inline]
    pub const fn turn(self) -> &'static [TurnStep] {
        &TurnStep::ALL
    }

    /// The deck supplies the library at setup. A constructed sideboard is a separate list
    /// (see [CR 100.4a]: "The four-card limit (see rule 100.2a) applies to the combined deck
    /// and sideboard.").
    ///
    /// The shared-deck format has one list, the shared library, and no sideboard.
    ///
    /// A Commander game has each seat's commander, then its library (see [CR 903.3]: "Each
    /// deck has a legendary card designated as its commander."), and no sideboard.
    ///
    /// [CR 100.4a]: https://yawgatog.com/resources/magic-rules/#R1004a
    /// [CR 903.3]: https://yawgatog.com/resources/magic-rules/#R9033
    pub const fn decks(self) -> &'static [DeckRole] {
        match self.0 {
            0 => &[DeckRole::Library, DeckRole::Sideboard],
            1 => &[DeckRole::SharedLibrary],
            _ => &[DeckRole::Commander, DeckRole::Library],
        }
    }

    /// Upper bound on sideboard size across formats, for stack-allocated determinization buffers.
    pub const MAX_SIDEBOARD: usize = 15;

    /// See [CR 100.4a]: "In constructed play, a sideboard may contain no more than fifteen cards."
    ///
    /// The shared-deck format has no sideboard, and neither does Commander (see [CR 903.5f]):
    /// "Commander games do not use sideboards."
    ///
    /// [CR 100.4a]: https://yawgatog.com/resources/magic-rules/#R1004a
    /// [CR 903.5f]: https://yawgatog.com/resources/magic-rules/#R9035f
    pub const fn maximum_sideboard(self) -> usize {
        match self.0 {
            0 => Self::MAX_SIDEBOARD,
            _ => 0,
        }
    }

    /// See [CR 704.5a]: "If a player has 0 or less life, that player loses the game."
    /// See [CR 704.5b]: "If a player attempted to draw a card from a library with no cards
    /// in it since the last time state-based actions were checked, that player loses the game."
    /// See [CR 704.5c]: "If a player has ten or more poison counters, that player loses the
    /// game."
    /// In a Commander game, see [CR 704.6c]: "a player who’s been dealt 21 or more combat
    /// damage by the same commander over the course of the game loses the game."
    ///
    /// [CR 704.5a]: https://yawgatog.com/resources/magic-rules/#R7045a
    /// [CR 704.5b]: https://yawgatog.com/resources/magic-rules/#R7045b
    /// [CR 704.5c]: https://yawgatog.com/resources/magic-rules/#R7045c
    /// [CR 704.6c]: https://yawgatog.com/resources/magic-rules/#R7046c
    #[inline]
    pub const fn losses(self) -> Losses {
        Losses {
            life: 0,
            empty_library: true,
            poison: 10,
            commander_damage: match self.0 {
                2 => Some(21),
                _ => None,
            },
        }
    }

    /// The result after a loss if at most one side is left, `remaining` being the players
    /// still in the game who do not lose now (`State::players`, which leaves out those who
    /// left earlier): none while more than one side is, and the game goes on without the
    /// losers. Without teams, each seat is
    /// its own side (see [CR 104.2a]: "A player still in the game wins the game if that
    /// player's opponents have all left the game."). No remaining side means a draw
    /// (see [CR 104.4a]: "If all the players remaining in a game lose simultaneously, the
    /// game is a draw.").
    ///
    /// [CR 104.2a]: https://yawgatog.com/resources/magic-rules/#R1042a
    /// [CR 104.4a]: https://yawgatog.com/resources/magic-rules/#R1044a
    #[inline]
    pub fn outcome_after_loss(self, remaining: PlayerSet) -> Option<Outcome> {
        debug_assert!(remaining.count() < u32::from(self.seats().max));
        match self.teams() {
            Teams::None => {
                if remaining.count() > 1 {
                    return None;
                }
                Some(remaining.sole().map_or(Outcome::Draw, Outcome::Win))
            }
        }
    }
}

#[cfg(test)]
mod tests;
