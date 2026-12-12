//! Destinations inside the start screen. The client owns the return path. Form
//! edits stay in their feature slots for the lifetime of the visit.

use crate::screens::{Screen, tools::Tool};
use game_manual::screens::table_entries::EntryMode;
use vellum_messages::Msg;

/// Details supplied by the running host. An unpackaged build may provide
/// just a commit, and a story need not specify either value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Build {
    pub version: Option<u64>,
    pub commit: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    SinglePlayer,
    Multiplayer,
    TableForm(EntryMode),
    About,
    DeveloperTools,
    Tool(Tool),
}

impl Page {
    /// Tools reuse the menu navigation stack while keeping their public routes.
    #[must_use]
    pub fn screen(self) -> Screen {
        if let Self::Tool(tool) = self {
            tool.screen()
        } else {
            Screen::Start
        }
    }

    /// The same message names the button on the parent and the page it opens.
    #[must_use]
    pub fn title(self) -> Msg {
        match self {
            Self::Home => Msg::screen_vellum(),
            Self::SinglePlayer => Msg::screen_single_player(),
            Self::Multiplayer => Msg::screen_multiplayer(),
            Self::TableForm(EntryMode::Host) => Msg::table_entry_host_table(),
            Self::TableForm(EntryMode::Join) => Msg::table_entry_join_table(),
            Self::About => Msg::screen_about(),
            Self::DeveloperTools => Msg::screen_developer_tools(),
            Self::Tool(tool) => tool.title(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// Only the story driver supplies this entry until the menu replaces Start.
    Preview,
    Visit(Page),
    Quit,
    Back,
}

/// Name of the scrollable region whose position follows the current page.
pub use kit_ui::widgets::amethyst::BODY;
