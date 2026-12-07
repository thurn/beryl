//! The game log's presentation state and messages.

mod history;
mod lines;
mod view;

pub use history::{LogEntry, Logged};
pub use lines::{LogKind, LogLine, Names, counter_name, learn_names, log_lines};

use kit_base::data::profiles::SlotName;
use std::borrow::Cow;
use std::convert::Infallible;

use game_table::profiles::Profile;
use game_table::table::Window;
use game_table::words::Words;
use kit_base::data::profiles::Piece;
use kit_base::geometry::Rect;
use kit_base::tokens::space;
use kit_scene::{Context, Feature};
use kit_ui::element::Element;

/// The name of the list, which the client scrolls to its foot.
pub const LIST: &str = "Game log";

pub struct GameLog;

#[derive(Debug, Default)]
pub struct State {
    pub open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Toggle,
    Close,
}

pub enum Request {
    /// The phone's settings sheet may be over the game screen when the log opens.
    DismissSheet,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    Column { toggle: Rect, panel: Rect },
    Sheet(Rect),
}

impl Layout {
    /// The log presentation mounted on the game screen, if this profile has one.
    #[must_use]
    pub fn for_profile(profile: Profile, open: bool) -> Option<Self> {
        profile
            .data()
            .hud
            .overlays
            .iter()
            .find_map(|piece| match piece {
                Piece::LogColumn => Some(Self::Column {
                    toggle: profile.slot(SlotName::LogToggle)?.rect,
                    panel: profile.slot(SlotName::Log)?.rect,
                }),
                Piece::LogSheet if open => Some(Self::Sheet(profile.slot(SlotName::Log)?.rect)),
                _ => None,
            })
    }

    /// The log presentation for a table in `window`, shifting the desktop column right of the
    /// shared piles when `shared` piles are active so the log does not cover them.
    #[must_use]
    pub fn for_table(profile: Profile, window: Window, open: bool, shared: bool) -> Option<Self> {
        let mut layout = Self::for_profile(profile, open)?;
        if shared && let Self::Column { panel, .. } = &mut layout {
            let table = profile.layout();
            let camera = table.fit(window);
            let column = table.shared_piles_bounds(&camera);
            panel.x = panel.x.max(column.x + column.width + space::M);
        }
        Some(layout)
    }

    /// The open desktop log panel's bounds when the column has entries to show, or `None` when
    /// closed, empty, or on profiles that show the log as a sheet.
    #[must_use]
    pub fn open_column_panel(
        profile: Profile,
        window: Window,
        open: bool,
        has_entries: bool,
        shared: bool,
    ) -> Option<Rect> {
        if !open || !has_entries {
            return None;
        }
        match Self::for_table(profile, window, open, shared)? {
            Self::Column { panel, .. } => Some(panel),
            Self::Sheet(_) => None,
        }
    }
}

pub struct Inputs<'a> {
    pub layout: Layout,
    pub history: &'a Logged,
    /// The player's language, for the case of a turn's heading.
    pub words: &'a Words,
}

/// The text a log row shows for `line`: a turn's heading in capitals, in a language that has
/// them, and any other line as it is.
#[must_use]
pub fn shown<'a>(line: &'a LogLine, words: &Words) -> Cow<'a, str> {
    match line.kind {
        LogKind::Turn => Cow::Owned(words.upper(&line.text)),
        LogKind::Counter | LogKind::Action => Cow::Borrowed(&line.text),
    }
}

impl Feature for GameLog {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = (Layout, Option<(u32, u32)>, Words);
    type Command = Infallible;
    type Request = Request;

    fn update(
        state: &mut State,
        message: &Message,
        context: &mut Context<'_, Infallible, Request>,
    ) -> bool {
        match message {
            Message::Toggle => {
                state.open = !state.open;
                context.request(Request::DismissSheet);
                true
            }
            Message::Close => std::mem::take(&mut state.open),
        }
    }

    fn view_key(state: &State, inputs: &Inputs<'_>) -> Self::ViewKey {
        let entries = inputs.history.entries();
        // The keys between these endpoints can only change if the last key
        // changes: undo truncates a suffix, and every new line gets a new key.
        let lines = if state.open {
            entries
                .first()
                .zip(entries.last())
                .map(|(first, last)| (first.key, last.key))
        } else {
            None
        };
        (inputs.layout, lines, inputs.words.clone())
    }

    fn view(state: &State, inputs: Inputs<'_>) -> Element {
        let entries = inputs.history.entries();
        match inputs.layout {
            Layout::Column { toggle, panel } => {
                view::log_column(state.open, entries, toggle, panel, inputs.words)
            }
            Layout::Sheet(area) => view::sheet(entries, area, inputs.words),
        }
    }
}
