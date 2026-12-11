//! A combo shortcut's run as the choice log records it ([`ComboEntry`]): the human started a
//! loop of their cards that the session repeated for them (`vellum_card::ComboDef`).

use serde::{Deserialize, Serialize};
use vellum_card::ComboDef;

use super::ZoneName;

/// One run of a combo shortcut, one entry of the choice log for the whole loop. Replay finds
/// the combo again by its card and pieces among those the game offers, and runs it again from
/// the same position with the same seed. The answers the session gave the human in the loop
/// are not recorded: they follow from the combo's definition. The agent's answers in the
/// loop's first iteration are recorded after this entry as ordinary entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComboEntry {
    /// The card the loop repeats ([`ComboDef::card`]).
    pub card: String,
    /// The cards the combo needs, and the zones they must be in ([`ComboDef::pieces`]).
    pub pieces: Vec<(String, ZoneName)>,
    /// How many iterations the human asked for; none for a combo that runs until the game ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// How many whole iterations ran before the run stopped.
    pub ran: u32,
}

impl ComboEntry {
    /// The entry of a run of `combo` for `count` iterations, before any has run.
    pub fn new(combo: &ComboDef, count: Option<u32>) -> ComboEntry {
        ComboEntry {
            card: combo.card.to_owned(),
            pieces: (combo.pieces.iter())
                .map(|&(card, zone)| (card.to_owned(), zone.into()))
                .collect(),
            count,
            ran: 0,
        }
    }

    /// Whether this entry records a run of `combo`.
    pub fn is_of(&self, combo: &ComboDef) -> bool {
        *self
            == ComboEntry {
                ran: self.ran,
                count: self.count,
                ..ComboEntry::new(combo, None)
            }
    }
}
