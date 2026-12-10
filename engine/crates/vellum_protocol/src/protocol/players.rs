//! The players of a view: each seated player's public state, by side.

use serde::{Deserialize, Serialize};

use super::{ObjectId, PlayerState, Side};

/// Every seated player's public state, indexed by [`Side`]: the viewer first, then each
/// other player in turn order after them. A player who left the game keeps their place, with
/// [`PlayerState::left`] set.
///
/// A game of two is written as `{"you": .., "opponent": ..}`, as it always was, so every
/// recording and fixture saved before games seated more still reads; a game of more is
/// written as `{"seats": [..]}`. Either reads back.
#[derive(Clone, Debug, PartialEq)]
pub struct Players {
    pub seats: Vec<PlayerState>,
}

impl Players {
    /// The players of a game of two.
    #[must_use]
    pub fn two(you: PlayerState, opponent: PlayerState) -> Players {
        Players {
            seats: vec![you, opponent],
        }
    }

    /// The public state for a seat relative to the viewer.
    ///
    /// # Panics
    ///
    /// If the game seats nobody at `side`.
    #[must_use]
    pub fn at(&self, side: Side) -> &PlayerState {
        &self.seats[side.index()]
    }

    /// [`Players::at`], to change.
    pub fn at_mut(&mut self, side: Side) -> &mut PlayerState {
        &mut self.seats[side.index()]
    }

    /// The viewer's own state.
    #[must_use]
    pub fn you(&self) -> &PlayerState {
        self.at(Side::YOU)
    }

    /// [`Players::you`], to change.
    pub fn you_mut(&mut self) -> &mut PlayerState {
        self.at_mut(Side::YOU)
    }

    /// Each seated player with their side, the viewer first, then in turn order.
    pub fn sides(&self) -> impl Iterator<Item = (Side, &PlayerState)> {
        self.seats
            .iter()
            .enumerate()
            .map(|(i, p)| (Side::new(u8::try_from(i).expect("a seat fits in u8")), p))
    }

    /// The viewer's opponents with their sides, in turn order after the viewer.
    pub fn opponents(&self) -> impl Iterator<Item = (Side, &PlayerState)> {
        self.sides().skip(1)
    }
}

impl Serialize for Players {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct as _;
        if let [you, opponent] = self.seats.as_slice() {
            let mut out = serializer.serialize_struct("Players", 2)?;
            out.serialize_field("you", you)?;
            out.serialize_field("opponent", opponent)?;
            out.end()
        } else {
            let mut out = serializer.serialize_struct("Players", 1)?;
            out.serialize_field("seats", &self.seats)?;
            out.end()
        }
    }
}

impl<'de> Deserialize<'de> for Players {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Players, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Written {
            seats: Option<Vec<PlayerState>>,
            you: Option<PlayerState>,
            opponent: Option<PlayerState>,
        }
        match Written::deserialize(deserializer)? {
            Written {
                seats: Some(seats),
                you: None,
                opponent: None,
            } => Ok(Players { seats }),
            Written {
                seats: None,
                you: Some(you),
                opponent: Some(opponent),
            } => Ok(Players::two(you, opponent)),
            _ => Err(serde::de::Error::custom(
                "players are either `seats`, or `you` and `opponent`",
            )),
        }
    }
}

/// The combat damage one commander has dealt a player over the course of the game (see
/// [CR 903.10a]): "A player who’s been dealt 21 or more combat damage by the same commander
/// over the course of the game loses the game."
///
/// [CR 903.10a]: https://yawgatog.com/resources/magic-rules/#R90310a
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommanderDamage {
    pub from: ObjectId,
    pub amount: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn players(seats: usize) -> Players {
        let states = (0..seats).map(|life| PlayerState::neutral(i64::try_from(life).unwrap()));
        Players {
            seats: states.collect(),
        }
    }

    /// A game of two is written as every view of one was before games seated more, and a game
    /// of more by its list of seats. Each reads back as written.
    #[test]
    fn players_are_written_by_side_and_read_back() {
        let two = serde_json::to_value(players(2)).unwrap();
        assert_eq!(two["you"]["life"], 0);
        assert_eq!(two["opponent"]["life"], 1);
        let four = serde_json::to_value(players(4)).unwrap();
        assert_eq!(four["seats"][3]["life"], 3);
        for written in [two, four] {
            let read: Players = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(serde_json::to_value(read).unwrap(), written);
        }
    }
}
