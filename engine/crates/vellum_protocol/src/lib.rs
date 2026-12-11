//! The wire types Vellum's interfaces read: the [`PlayerView`](protocol::PlayerView) protocol,
//! the scripts that animate one view into the next ([`script`]), prompts ([`prompt`]) and the
//! app's IPC names and messages ([`ipc`]). It also supplies the session ID allocator and
//! the wire fingerprint used to check link compatibility. Engine sessions, manual tables and
//! clients such as the client all use the same protocol.

pub mod card_records;
pub mod ipc;
mod performance_probe;
pub mod prompt;
pub mod protocol;
pub mod script;
mod session_ids;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod wire_fingerprint;

use std::fmt;
use std::path::Path;

use vellum_messages::Msg;

use crate::prompt::MsgText;
use serde::{Deserialize, Serialize};

pub use performance_probe::performance_probe;
pub use protocol::{CandidateIndex, DecisionId, PlayerView, SessionId, Status, StopsSetting};
pub use session_ids::SessionIds;
pub use vellum_card::Seat;

/// The lowercase hexadecimal fingerprint of the Rust table protocol and link envelopes.
pub const WIRE_HASH: &str = env!("VELLUM_WIRE_HASH");

/// The wire fingerprint extended with additional definitions in order.
pub fn wire_hash(extra: &[&str]) -> String {
    let mut hash = u64::from_str_radix(WIRE_HASH, 16).expect("build.rs emits a hex hash");
    hash = extra.iter().fold(hash, |hash, definition| {
        wire_fingerprint::definition(hash, definition)
    });
    format!("{hash:016x}")
}

/// An agent a human can play against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    pub name: String,
    /// What a human calls it.
    pub title: Msg,
    pub description: Msg,
}

/// A view of one session, as the app sends it to the UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUpdate {
    /// Session numbers only grow, so the UI can drop a view from a replaced game.
    pub session: SessionId,
    pub view: PlayerView,
}

/// Why a session could not start or take a command. Commands return it to the UI as is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionError {
    UnknownAgent {
        name: String,
    },
    UnknownCard {
        name: String,
    },
    /// The decklists do not make a game.
    Deck {
        reason: Msg,
    },
    /// The command names a session other than the one in progress: it was replaced, or never
    /// started.
    StaleSession {
        session: SessionId,
    },
    /// No decision of the human's is open: the agent is deciding, the open one was answered
    /// already, or the game is over.
    NotDeciding,
    /// The answer names a decision other than the open one.
    StaleDecision {
        decision: DecisionId,
        open: DecisionId,
    },
    NoSuchCandidate {
        index: CandidateIndex,
        candidates: usize,
    },
    /// The open decision is not part of a cast the human may take back.
    NotCancellable,
    /// The human has no answer to take back: none since the opponent last decided or since
    /// something came out they could not know before.
    NothingToUndo,
    /// The open decision is no priority from which to pass on to a later stop.
    NoPassOn,
    /// The open decision offers no combo shortcut numbered `offer`
    /// ([`crate::protocol::DecisionView::combos`]).
    NoCombo {
        offer: u16,
    },
    /// The session does not hold the state of the open decision's prompt: a click has nothing
    /// to change, and the decision is answered by its candidates.
    PromptNotHeld,
    /// The click names a state of the open prompt other than the one it is in.
    StalePrompt {
        revision: u32,
        open: u32,
    },
    /// The session's thread has ended.
    Ended,
    BadReplay {
        reason: Msg,
    },
    /// The replay file was written by a newer build, in a format version this build cannot
    /// read: `found` is the file's, `supported` the newest this build reads. The file may be
    /// fine, so it is left alone.
    NewerFormat {
        found: u32,
        supported: u32,
    },
    Io {
        reason: Msg,
    },
}

impl SessionError {
    /// The error for a failed read or write of `path`.
    pub fn io(path: &Path) -> impl FnOnce(std::io::Error) -> SessionError + '_ {
        move |e| SessionError::Io {
            reason: Msg::error_io(path.display().to_string(), e.to_string()),
        }
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::UnknownAgent { name } => write!(f, "no agent is named {name:?}"),
            SessionError::UnknownCard { name } => write!(f, "no card is named {name:?}"),
            SessionError::Deck { reason } => {
                write!(f, "the decks do not make a game: {}", MsgText(reason))
            }
            SessionError::StaleSession { session } => {
                write!(f, "game {} is not in progress", session.0)
            }
            SessionError::NotDeciding => write!(f, "no decision is open"),
            SessionError::StaleDecision { decision, open } => write!(
                f,
                "decision {} of game {} is not the open one, {} of game {}",
                decision.seq, decision.session.0, open.seq, open.session.0
            ),
            SessionError::NoSuchCandidate { index, candidates } => {
                write!(f, "candidate {} of {candidates}", index.0)
            }
            SessionError::NotCancellable => write!(f, "nothing being cast can be taken back"),
            SessionError::NothingToUndo => write!(f, "no answer to take back"),
            SessionError::NoPassOn => write!(f, "no later stop to pass on to"),
            SessionError::NoCombo { offer } => write!(f, "no combo {offer} is offered"),
            SessionError::PromptNotHeld => write!(f, "the open prompt takes no clicks"),
            SessionError::StalePrompt { revision, open } => write!(
                f,
                "state {revision} of the open prompt is not the one it is in, {open}"
            ),
            SessionError::Ended => write!(f, "the session has ended"),
            SessionError::BadReplay { reason } => write!(f, "not a replay: {}", MsgText(reason)),
            SessionError::NewerFormat { found, supported } => write!(
                f,
                "the file is version {found}, from a newer build: this one reads up to {supported}"
            ),
            SessionError::Io { reason } => write!(f, "{}", MsgText(reason)),
        }
    }
}

impl std::error::Error for SessionError {}

/// The UI's request for a game: the decks it names against `agent`, the human in seat 0 under
/// the smart stops.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    pub agent: String,
    /// The game's seed; none picks one from the clock.
    pub seed: Option<u32>,
    /// Deal the game the AI judges fairest of many, searched from the seed ([`crate::fair`]).
    #[serde(default)]
    pub fair: bool,
    /// The human's deck, by key from [`DECKS`], or [`RANDOM_DECK`]. A request from before this
    /// field existed names no deck and gets [`RANDOM_DECK`]. A shared deck is the one library
    /// both players draw from, and then `opponent_deck` is ignored.
    #[serde(default = "random_deck")]
    pub deck: String,
    /// The opponent's deck, by key from [`DECKS`] (a constructed one), or [`RANDOM_DECK`].
    /// None plays the mirror of `deck`, as every request did before this field existed.
    #[serde(default)]
    pub opponent_deck: Option<String>,
    /// The engine steps the ladder's champion searches a decision when it is `agent`, which
    /// the start screen's effort slider sets. None, or another agent, keeps the agent's own.
    #[serde(default)]
    pub work: Option<u64>,
    /// The format by [`DeckChoice::format`]'s name, `"commander"` for a Commander game. None
    /// is the format `deck` implies: constructed, or the shared-deck format for a shared deck.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// How many AI opponents the human plays against: none is one. A Commander game seats the
    /// human and up to five opponents, which take the other decks of that format in the order
    /// [`DECKS`] lists them, starting over when there are more opponents than decks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opponents: Option<u8>,
}

/// The deck key a [`StartRequest`] names when it names none: [`RANDOM_DECK`].
fn random_deck() -> String {
    RANDOM_DECK.to_owned()
}

/// The deck key that asks the session to pick one of the constructed decks of [`DECKS`] from
/// the game's seed, so that a seed replays the same decks.
pub const RANDOM_DECK: &str = "random";

/// A deck a player can start a game with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeckChoice {
    /// The key a [`StartRequest::deck`] names it by.
    pub key: &'static str,
    /// What the start screen calls it.
    pub title: &'static str,
    /// The subtitle shown under "New Game" when this deck is chosen and shared. A game of
    /// constructed decks is subtitled with both decks instead.
    pub subtitle: &'static str,
    /// Whether both players draw from one shared library, as in the shared-deck format.
    pub shared: bool,
    /// The format a deck is built for when it is not constructed or shared, by the name a
    /// [`StartRequest::format`] gives it (`"commander"`): such a deck plays only in its
    /// format, against the other decks of it. None for a constructed or shared deck.
    pub format: Option<&'static str>,
}

/// The [`StartRequest::format`] and [`DeckChoice::format`] name of Commander.
pub const COMMANDER_FORMAT: &str = "commander";

/// The decks the start screen offers, in the order it lists them.
pub const DECKS: [DeckChoice; 13] = [
    DeckChoice {
        key: "forgetful-fish",
        title: "Dandân",
        subtitle: "Dandân · shared deck",
        shared: true,
        format: None,
    },
    DeckChoice {
        key: "dimir-hogaak",
        title: "Dimir Hogaak",
        subtitle: "Dimir Hogaak mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-omni-aluren",
        title: "Omni-Aluren",
        subtitle: "Omni-Aluren mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-jeskai-control",
        title: "Jeskai Control",
        subtitle: "Jeskai Control mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-deadguy-ale",
        title: "Deadguy Ale",
        subtitle: "Deadguy Ale mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-eldrazi-aggro",
        title: "Eldrazi Aggro",
        subtitle: "Eldrazi Aggro mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-lands",
        title: "Lands",
        subtitle: "Lands mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-badgermole-elves",
        title: "Badgermole Elves",
        subtitle: "Badgermole Elves mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "legacy-doomsday",
        title: "Doomsday",
        subtitle: "Doomsday mirror",
        shared: false,
        format: None,
    },
    DeckChoice {
        key: "commander-adeline",
        title: "Adeline",
        subtitle: "Adeline · Commander",
        shared: false,
        format: Some(COMMANDER_FORMAT),
    },
    DeckChoice {
        key: "commander-urza",
        title: "Urza",
        subtitle: "Urza · Commander",
        shared: false,
        format: Some(COMMANDER_FORMAT),
    },
    DeckChoice {
        key: "commander-reki",
        title: "Reki",
        subtitle: "Reki · Commander",
        shared: false,
        format: Some(COMMANDER_FORMAT),
    },
    DeckChoice {
        key: "commander-griselbrand",
        title: "Griselbrand",
        subtitle: "Griselbrand · Commander",
        shared: false,
        format: Some(COMMANDER_FORMAT),
    },
];
