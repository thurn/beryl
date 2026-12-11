//! Accessors that tell the host when the client is idle on the start screen and safe to swap to a
//! newly downloaded version of the library.

use app_screens::screens::{Screen, start};

use super::Client;
use crate::command::Request;

impl Client {
    /// The screen the client is showing.
    #[must_use]
    pub fn screen(&self) -> Screen {
        self.features.screen
    }

    /// Whether a sheet (settings, bug report or analytics) is open over the screen.
    #[must_use]
    pub fn sheet_open(&self) -> bool {
        self.features.sheet.is_some()
    }

    /// Whether an engine game is in progress.
    #[must_use]
    pub fn game_in_progress(&self) -> bool {
        start::in_progress(self.show.latest().map(|update| &update.view))
    }

    /// The latest view of the engine game, if the client has one.
    #[must_use]
    pub fn game_view(&self) -> Option<&vellum_protocol::PlayerView> {
        self.show.latest().map(|update| &update.view)
    }

    /// Whether a manual table has a connected peer.
    #[must_use]
    pub fn table_connected(&self) -> bool {
        self.features.table_connected
    }

    /// Whether `Request::Quit` is queued to be drained by the host.
    #[must_use]
    pub fn quit_pending(&self) -> bool {
        self.requests
            .iter()
            .any(|request| matches!(request, Request::Quit))
    }
}
