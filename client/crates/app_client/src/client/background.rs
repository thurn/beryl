//! Muting in the background: the sound levels the host plays at while the window has no focus.

use super::Client;
use crate::command::Request;

/// Whether the window is in the background.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Background {
    /// Whether the host has said the window lost focus (`Lifecycle::Focused(false)`). False
    /// before it has, and always on a phone, which never says it.
    unfocused: bool,
}

impl Client {
    /// The window gained or lost focus. The sound levels are sent again, since the effective
    /// mute depends on it.
    pub(super) fn window_focused(&mut self, focused: bool) {
        if !focused {
            self.release_held_on_focus_loss();
        }
        if self.features.background.unfocused == focused {
            self.features.background.unfocused = !focused;
            self.send_audio();
        }
    }

    /// Tells the host the sound levels. The sound is muted by the Mute setting, or by Mute in
    /// background while the window has no focus.
    pub(super) fn send_audio(&mut self) {
        let in_background = self.features.background.unfocused && self.settings.mute_in_background;
        self.requests.push_back(Request::Audio {
            master: self.settings.master,
            music: self.settings.music,
            effects: self.settings.effects,
            muted: self.settings.muted || in_background,
        });
    }
}
