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

    /// Whether a manual table has a connected peer.
    #[must_use]
    pub fn table_connected(&self) -> bool {
        self.features.table_connected
    }

    /// Swapping discards transient input state. A held press, an editor or a
    /// pending action must finish first. The menu's light and particles never
    /// make it busy, even when the display is drawing every frame.
    #[must_use]
    pub fn ready_for_swap(&self) -> bool {
        !self.features.resuming()
            && !self.sheet_open()
            && !self.game_in_progress()
            && !self.table_connected()
            && !self.quit_pending()
            && !self.features.start_dealing()
            && !self.features.start_dropdown_open()
            && !self.layer.menu_open()
            && self.layer.edited_id().is_none()
            && !self.routes.manipulating()
            && !self.routes.scrolling.moving(self.now, &self.data().pointer)
            && self
                .features
                .menu
                .as_ref()
                .is_none_or(|menu| menu.can_swap(self.features.retry.reopen.is_some()))
    }

    /// Whether `Request::Quit` is queued to be drained by the host.
    #[must_use]
    pub fn quit_pending(&self) -> bool {
        self.requests
            .iter()
            .any(|request| matches!(request, Request::Quit))
    }
}
