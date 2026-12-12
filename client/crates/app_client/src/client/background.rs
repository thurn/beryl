//! Muting in the background: the sound levels the host plays at while the window has no focus.

use super::Client;
use crate::command::{Cursor, Request};
use vellum_protocol::protocol::DecisionId;

/// Whether the window is in the background.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Background {
    /// Whether the host has said the window lost focus (`Lifecycle::Focused(false)`). False
    /// before it has, and always on a phone, which never says it.
    pub(super) unfocused: bool,
    pub(super) suspended: bool,
    /// The pointer's shape the host was last asked for.
    cursor: Cursor,
    /// The decision that was waiting for an answer when the window lost focus, or that the host
    /// was last told about by `Request::Attention`. A decision is announced once.
    announced: Option<DecisionId>,
}

impl Client {
    /// The window gained or lost focus. The sound levels are sent again, since the effective
    /// mute depends on it.
    pub(super) fn window_focused(&mut self, focused: bool) {
        if !focused {
            self.release_held_on_focus_loss();
            // A prompt that was already waiting is not news.
            if !self.features.background.unfocused {
                self.features.background.announced = self.features.prompts.decision();
            }
        }
        if self.features.background.unfocused == focused {
            self.features.background.unfocused = !focused;
            self.send_audio();
        }
    }

    /// Asks the host to draw the pointer as `cursor`, when it is not drawn so already.
    pub(super) fn follow_cursor(&mut self, cursor: Cursor) {
        if self.features.background.cursor != cursor {
            self.features.background.cursor = cursor;
            self.requests.push_back(Request::SetCursor(cursor));
        }
    }

    /// Asks the host for the player's attention once when, with the window unfocused, a new
    /// decision starts waiting for the player's answer.
    pub(super) fn follow_attention(&mut self) {
        let background = &mut self.features.background;
        if !background.unfocused {
            return;
        }
        let decision = self.features.prompts.decision();
        if decision.is_some() && decision != background.announced {
            background.announced = decision;
            self.requests.push_back(Request::Attention);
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
