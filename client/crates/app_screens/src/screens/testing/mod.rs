//! The recordings browser and the seat to replay from, and the card playground: a field that
//! finds a card, the list of its playground examples, and the dock that switches between them
//! while one is played (`dock`).

pub mod dock;
mod menu;
pub mod playground;
mod view;

use std::sync::Arc;

use game_table::table::Window;
use game_table::words::Words;
use kit_scene::{Context, Feature};
use kit_ui::element::Element;
use kit_ui::widgets::FieldState;
use kit_ui::widgets::screen::ScreenColumn;
use vellum_protocol::protocol::Side;

pub const FILTER: &str = "filter";
/// The field a card for the playground is typed into.
pub const CARD: &str = "card";

pub struct TestingScreen;

#[derive(Debug)]
pub struct State {
    pub recordings: Vec<String>,
    stories: Arc<[String]>,
    selected: Option<String>,
    played: Option<u16>,
    no_match: bool,
    seat: Side,
    filter: String,
    offset: usize,
    /// What the card field holds.
    card: String,
    /// The card the session found for what the card field holds, if any.
    found: Option<String>,
    /// The examples of the card last picked, or why it has none.
    examples: Option<Result<playground::Card, String>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            recordings: Vec::new(),
            stories: Arc::default(),
            selected: None,
            played: None,
            no_match: false,
            seat: Side::YOU,
            filter: String::new(),
            offset: 0,
            card: String::new(),
            found: None,
            examples: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Select(String),
    ReplaySelected(String),
    Recordings(Vec<String>),
    Stories(Arc<[String]>),
    Story(String),
    Replay {
        recording: u16,
    },
    Seat(Side),
    Filter(String),
    Offset(usize),
    /// The card field changed.
    Card(String),
    /// The session's closest card for what the card field held.
    Found {
        text: String,
        card: Option<String>,
    },
    /// Pick the card found, which lists its examples.
    Pick,
    /// The examples of the card picked, or why it has none.
    Examples(Result<playground::Card, String>),
    /// Play the picked card's example at this index.
    Play(u16),
}

pub enum Request {
    PageChanged,
    Details,
    Replay {
        name: String,
        seat: Side,
    },
    Story(String),
    /// Find the card closest to this text.
    Find(String),
    /// List this card's examples.
    Examples(String),
    /// Play the card's example at the index.
    Play(playground::Card, u16),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inputs {
    pub tool: Option<super::tools::Tool>,
    pub window: Window,
    /// Turns the screen's messages into text.
    pub words: Words,
    pub column: Option<ScreenColumn>,
    pub filter: FieldState,
    pub card: FieldState,
}

impl Feature for TestingScreen {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs;
    type ViewKey = Inputs;
    type Command = std::convert::Infallible;
    type Request = Request;

    fn update(
        state: &mut State,
        message: &Message,
        context: &mut Context<'_, Self::Command, Request>,
    ) -> bool {
        match message {
            Message::Recordings(names) => {
                if *names != state.recordings {
                    state.recordings.clone_from(names);
                    state.offset = 0;
                }
            }
            Message::Select(name) => {
                if !state.recordings.contains(name) {
                    return false;
                }
                state.selected = Some(name.clone());
                context.request(Request::Details);
            }
            Message::ReplaySelected(name) => {
                if state.selected.as_ref() == Some(name) && state.recordings.contains(name) {
                    context.request(Request::Replay {
                        name: name.clone(),
                        seat: state.seat,
                    });
                }
                return false;
            }
            Message::Stories(names) => state.stories = Arc::clone(names),
            Message::Story(name) => {
                if state.stories.contains(name) {
                    context.request(Request::Story(name.clone()));
                }
                return false;
            }
            Message::Seat(seat) => state.seat = *seat,
            Message::Filter(text) => {
                state.filter.clone_from(text);
                state.offset = 0;
            }
            Message::Offset(offset) => {
                if *offset >= state.recordings.len() {
                    return false;
                }
                state.offset = *offset;
                context.request(Request::PageChanged);
            }
            Message::Card(text) => {
                state.card.clone_from(text);
                state.found = None;
                state.no_match = false;
                context.request(Request::Find(text.clone()));
            }
            Message::Found { text, card } => {
                if *text != state.card {
                    return false;
                }
                state.no_match = card.is_none();
                state.found.clone_from(card);
            }
            Message::Pick => {
                let Some(card) = &state.found else {
                    return false;
                };
                context.request(Request::Examples(card.clone()));
                state.examples = None;
                state.played = None;
            }
            Message::Examples(examples) => state.examples = Some(examples.clone()),
            Message::Play(index) => {
                if let Some(Ok(card)) = &state.examples
                    && usize::from(*index) < card.examples.len()
                {
                    state.played = Some(*index);
                    context.request(Request::Play(card.clone(), *index));
                } else {
                    return false;
                }
            }
            Message::Replay { recording } => {
                if let Some(name) = state.recordings.get(usize::from(*recording)) {
                    context.request(Request::Replay {
                        name: name.clone(),
                        seat: state.seat,
                    });
                }
                return false;
            }
        }
        true
    }

    fn view_key(_: &State, inputs: &Inputs) -> Inputs {
        inputs.clone()
    }

    fn view(state: &State, inputs: Inputs) -> Element {
        if let Some(tool) = inputs.tool {
            return menu::view(state, &inputs, tool);
        }
        view::testing(state, &inputs)
    }
}
