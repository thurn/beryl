//! Where a run's game starts: dealt from a deck and played to its end, or at a card spec
//! moment and played until the viewer's first decision there has been finished.

use std::fmt;

/// Where a run's game starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// A game of a deck dealt from the run's seed, played with random input to its end.
    Deck {
        /// A key in `vellum_protocol::DECKS`.
        deck: String,
    },
    /// The game of a card spec moment, started as `just client spec` starts it live
    /// (`vellum_cli::specs::prepare`). The run takes no random actions: it waits for the
    /// viewer's first decision there, hands it to a `Completer`, and passes once that decision
    /// has closed and the next view has arrived.
    Scenario {
        /// The card, by its name or slug.
        card: String,
        /// The moment's name in the card's spec, as `just client spec <card>` lists it.
        scenario: String,
    },
}

impl Start {
    /// Its part of a file name: the deck, or the card and scenario joined by a dash.
    #[must_use]
    pub fn file_part(&self) -> String {
        match self {
            Self::Deck { deck } => deck.clone(),
            Self::Scenario { card, scenario } => format!("{card}-{scenario}"),
        }
    }
}

/// Its option on the command line: `--deck <deck>` or `--scenario <card>/<scenario>`.
impl fmt::Display for Start {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Deck { deck } => write!(f, "--deck {deck}"),
            Self::Scenario { card, scenario } => write!(f, "--scenario {card}/{scenario}"),
        }
    }
}
