//! Muting in the background: the sound levels the host plays at while the window has no focus.

use super::Client;
use crate::command::Request;

impl Client {
    /// The window gained or lost focus. The sound levels are sent again, since the effective
    /// mute depends on it.
    pub(super) fn window_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.send_audio();
        }
    }

    /// Tells the host the sound levels. The sound is muted by the Mute setting, or by Mute in
    /// background while the window has no focus.
    pub(super) fn send_audio(&mut self) {
        let in_background = !self.focused && self.settings.mute_in_background;
        self.requests.push_back(Request::Audio {
            master: self.settings.master,
            music: self.settings.music,
            effects: self.settings.effects,
            muted: self.settings.muted || in_background,
        });
    }
}
