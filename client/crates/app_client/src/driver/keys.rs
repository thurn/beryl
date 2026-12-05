//! The page's keyboard and host actions: typing into a field, pressing keys and chords, and
//! answering what the client asks of the platform.

use super::{KeyChord, Page};
use crate::client;
use client::{Input, Request};
use kit_ui::element::Chord;
use kit_ui::input::{
    Input as DeviceInput, Key, KeyCode, KeyPhase, Nav, NavEvent, NavPhase, PadEvent, TextChange,
};

impl Page {
    /// Presses the field `locator` names and types `text` at its caret, as a desktop host
    /// sends typed characters.
    pub fn type_text(&mut self, locator: &str, text: &str) {
        self.press(locator);
        self.give(Input::Device(DeviceInput::Text(TextChange::Insert(
            text.to_owned(),
        ))));
        self.render();
    }

    /// Presses and releases the keys of `binding`, written as a shortcut is, such as
    /// `Shift+ArrowLeft` or `Cmd+X`, on the platform the client was told of (the Mac until
    /// `Input::Platform` says otherwise).
    ///
    /// # Panics
    ///
    /// When the binding names a key or modifier the client's input does not carry.
    pub fn chord(&mut self, binding: &str) {
        let chord = Chord::parse(binding, self.client.mac())
            .unwrap_or_else(|| panic!("{binding:?} is not a chord"));
        for phase in [KeyPhase::Down, KeyPhase::Up] {
            self.give(Input::Device(DeviceInput::Key(Key {
                code: chord.key,
                phase,
                modifiers: chord.modifiers,
            })));
        }
        self.render();
    }

    /// Hands the client `input` as a host would, such as the clipboard's text for
    /// `Input::Paste`.
    pub fn give_input(&mut self, input: Input) {
        self.give(input);
        self.render();
    }

    /// What the text field named `name` holds.
    #[must_use]
    pub fn field(&self, name: &str) -> kit_ui::widgets::FieldState {
        self.client.field(name)
    }

    /// The next thing the client asked of the platform, if any.
    pub fn next_request(&mut self) -> Option<Request> {
        self.client.next_request()
    }

    /// Presses and releases a key.
    pub fn key(&mut self, code: KeyCode) {
        self.key_chord(KeyChord::plain(code));
    }

    /// Presses and releases the key of `chord` with its modifiers held, as a `key` action does.
    pub fn key_chord(&mut self, chord: KeyChord) {
        let modifiers = chord.modifiers(self.client.mac());
        for phase in [KeyPhase::Down, KeyPhase::Up] {
            self.give(Input::Device(DeviceInput::Key(Key {
                code: chord.code,
                phase,
                modifiers,
            })));
        }
        self.render();
    }

    /// Presses and releases a navigation action, as the bindings give it for a key or a
    /// controller button, as a `nav` action does.
    pub fn nav(&mut self, action: Nav) {
        for phase in [NavPhase::Down, NavPhase::Up] {
            self.give(Input::Device(DeviceInput::Nav(NavEvent { action, phase })));
        }
        self.render();
    }

    /// Hands the client a controller event as the desktop host would, as a `pad` action does.
    pub fn pad(&mut self, event: PadEvent) {
        self.give(Input::Device(DeviceInput::Pad(event)));
        self.render();
    }

    /// The last navigation action or controller event the client took
    /// (`Client::last_nav_input`).
    #[must_use]
    pub fn last_nav_input(&self) -> Option<&DeviceInput> {
        self.client.last_nav_input()
    }

    /// The thing keyboard focus is on, if any (`Client::focus`), and whether its highlight
    /// shows.
    #[must_use]
    pub fn focus(&self) -> (Option<crate::Focus>, bool) {
        (self.client.focus(), self.client.focus_shown())
    }

    /// The focus targets of the frame drawn now (`Client::focus_targets`).
    pub fn focus_targets(&mut self) -> Vec<kit_scene::targets::Target> {
        self.render();
        self.client.focus_targets()
    }

    /// Resizes the page's window to `window`, sending `Input::Device(Surface { .. })` without
    /// restarting the recording.
    pub fn resize(&mut self, window: game_table::table::Window) {
        self.size = window.size;
        self.scale = window.scale;
        self.safe_area = window.safe_area;
        self.give(Input::Device(DeviceInput::Surface {
            size: window.size,
            scale: window.scale,
            safe_area: window.safe_area,
        }));
        self.render();
    }

    /// Enables recording of script history on the underlying client (`Client::record`).
    pub fn record(&mut self) {
        self.client.record();
    }

    /// The record of every script given since `record` was called (`Client::history`).
    #[must_use]
    pub fn history(&self) -> &[game_play::play::record::ScriptRecord] {
        self.client.history()
    }
}
