//! The Analytics prompt: the question, asked once before the first match an install plays,
//! whether crash reports and gameplay logs may be sent. The client builds it, not the engine, so
//! the game does not wait on it and no replay records it. Its state also holds the two facts the
//! client needs to decide whether to ask: whether the host has anywhere to send to, and whether
//! the player has just chosen a match on the start screen.

mod view;

use game_table::profiles::Profile;
use game_table::table::Window;
use kit_base::data::profiles::SlotName;
use kit_scene::{Context, Feature, Slot};
use kit_ui::element::Element;

pub struct AnalyticsSheet;

/// The prompt's title, as the owner wrote it.
pub const TITLE: &str = "Analytics";
/// The prompt's question, as the owner wrote it.
pub const BODY: &str = "Is it ok if we collect anonymized crash reports and gameplay logs in \
                        order to help with debugging? You can change this at any time in the \
                        Settings.";

#[allow(clippy::struct_excessive_bools)] // Each is one independent fact about this run.
#[derive(Debug, Default)]
pub struct State {
    /// Whether the host said that telemetry has a destination. A build made without any, as
    /// every build is until the owner's projects exist, never asks.
    pub destination: bool,
    /// Whether the player has started a match from the start screen whose first view has not
    /// arrived yet. A game resumed at launch, a replay and a story start no match, so the
    /// prompt never opens over them on its own.
    pub match_chosen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// Opens the prompt, as a story's recorded open event does.
    Open,
    /// The player pressed Yes (`true`) or No (`false`).
    Answer(bool),
    /// The host said whether telemetry has a destination.
    Destination(bool),
    /// The player started a match (`true`), or its first view has arrived (`false`).
    MatchChosen(bool),
}

pub enum Command {}

pub enum Request {
    Open,
    Answer(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub window: Window,
    pub layout: Layout,
}

/// The prompt's geometry for this window: the panel takes the settings sheet's slot width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    slot: Slot,
}

impl Layout {
    #[must_use]
    pub fn new(profile: Profile<'_>) -> Self {
        Self {
            slot: profile
                .slot(SlotName::SettingsSheet)
                .expect("validated settings slot"),
        }
    }
}

impl Feature for AnalyticsSheet {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs;
    type ViewKey = Inputs;
    type Command = Command;
    type Request = Request;

    fn update(
        state: &mut State,
        message: &Message,
        context: &mut Context<'_, Command, Request>,
    ) -> bool {
        match *message {
            Message::Open => context.request(Request::Open),
            Message::Answer(yes) => context.request(Request::Answer(yes)),
            Message::Destination(destination) => state.destination = destination,
            Message::MatchChosen(chosen) => state.match_chosen = chosen,
        }
        false
    }

    fn view_key(_: &State, inputs: &Inputs) -> Inputs {
        *inputs
    }

    fn view(_: &State, inputs: Inputs) -> Element {
        view::analytics(inputs)
    }
}
