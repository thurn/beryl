//! What the player view says of each player beyond their life and zones: a dungeon, a revealed
//! companion and the rule effects shown on them.

use serde::{Deserialize, Serialize};

/// A dungeon a player has in the command zone (CR 309.2b): its rooms and the one their
/// venture marker is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DungeonView {
    /// The dungeon card's name.
    pub name: String,
    /// The rooms' names, topmost first.
    pub rooms: Vec<String>,
    /// The room the venture marker is on, by its place in `rooms`.
    pub room: u8,
}

/// Public information about a player's revealed companion.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionView {
    pub name: String,
    /// The current priority decision offers the special action to this player.
    pub can_pay: bool,
}

/// A public rule effect shown on a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayerDesignation {
    ProtectionFromEverything,
    /// The player is the monarch.
    Monarch,
    /// The player has the initiative.
    Initiative,
    /// The player has the city’s blessing.
    CitysBlessing,
}

impl PlayerDesignation {
    /// The title displayed when inspecting this effect.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::ProtectionFromEverything => "Protection from Everything",
            Self::Monarch => "The Monarch",
            Self::Initiative => "The Initiative",
            Self::CitysBlessing => "The City's Blessing",
        }
    }
}
