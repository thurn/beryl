//! `Side`: a player as one viewer sees them.

use serde::{Deserialize, Serialize};

/// A player, relative to the viewer: the player's seat position after the viewer in turn
/// order. 0 is the viewer, 1 is the next player, and so on. A player's `Side` never changes
/// during a game.
///
/// Serde writes 0 as `"you"`, 1 as `"opponent"` and `k >= 2` as `"opponent-k"`, so recordings
/// and fixtures made when `Side` had two values still load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side(u8);

impl Side {
    /// The viewer.
    pub const YOU: Side = Side(0);
    /// The next player after the viewer: the only opponent in a two-player game.
    pub const OPPONENT: Side = Side(1);

    /// The side at position `index` after the viewer.
    pub const fn new(index: u8) -> Side {
        Side(index)
    }

    /// The position after the viewer: 0 for the viewer.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

impl Serialize for Side {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            0 => serializer.serialize_str("you"),
            1 => serializer.serialize_str("opponent"),
            k => serializer.collect_str(&format_args!("opponent-{k}")),
        }
    }
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Side, D::Error> {
        struct SideVisitor;
        impl serde::de::Visitor<'_> for SideVisitor {
            type Value = Side;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str(r#""you", "opponent" or "opponent-k""#)
            }
            fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Side, E> {
                match text {
                    "you" => Ok(Side::YOU),
                    "opponent" => Ok(Side::OPPONENT),
                    _ => text
                        .strip_prefix("opponent-")
                        .and_then(|k| k.parse::<u8>().ok())
                        .filter(|k| *k >= 2)
                        .map(Side)
                        .ok_or_else(|| E::invalid_value(serde::de::Unexpected::Str(text), &self)),
                }
            }
        }
        deserializer.deserialize_str(SideVisitor)
    }
}
