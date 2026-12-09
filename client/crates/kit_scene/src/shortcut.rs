//! Keyboard shortcuts as data (docs/vellum-3d-architecture.md, "Toolkit capabilities"): each
//! feature declares the shortcuts it answers on its registry entry, the keys and what they do,
//! and the client's router sends a key that no focused element took to the feature that
//! declared it. The registry can then list every shortcut, and a menu row or tooltip can show a
//! shortcut's keys from the same declaration (`Shortcut::describe`).

use kit_ui::element::{Chord, Part, describe};
use vellum_messages::MessageId;

use crate::rebinds::Rebinds;

/// The words that name what a shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// Fixed English text, for a shortcut whose message has not been written yet.
    Text(&'static str),
    /// A message without arguments, which the reader formats.
    Message(MessageId),
}

impl Label {
    /// The label as plain text, using `format` to turn a message into text.
    #[must_use]
    pub fn text(self, format: impl FnOnce(MessageId) -> String) -> String {
        match self {
            Label::Text(text) => text.to_owned(),
            Label::Message(id) => format(id),
        }
    }
}

/// Where a declared shortcut's keys come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    /// One binding, written as the web interface writes one for the Mac, such as
    /// `Cmd+Shift+B` (`Chord::parse` reads `Cmd` as Control elsewhere).
    Binding(&'static str),
    /// The keys of the app's command with this id, which a player may bind to other keys: its
    /// own key and aliases, or the player's binding.
    Command(&'static str),
    /// Every command of the app's group of commands with this name, each on its keys as
    /// `Command` finds them.
    Commands(&'static str),
    /// The keys of the row of `data/client/input.json` with this id, as the player's bindings
    /// have them (`Rebinds::keys`): its default key and aliases until the player rebinds it,
    /// and then only the key they chose.
    Action(&'static str),
}

/// When a declared shortcut is asked about a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// While its feature is shown. These are asked first.
    Shown,
    /// On every screen, after the shortcuts of the features shown and after Escape has closed
    /// the sheet or menu drawn over the rest.
    App,
}

/// A keyboard shortcut a feature declares: its keys, the words that name what it does, and
/// when it is asked. The feature turns a press of it into a message (`Pressed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub keys: Keys,
    pub label: Label,
    pub reach: Reach,
}

impl Shortcut {
    /// The shortcut `binding`, which does what the message `label` says while its feature is
    /// shown.
    #[must_use]
    pub const fn binding_said(binding: &'static str, label: MessageId) -> Self {
        Self {
            keys: Keys::Binding(binding),
            label: Label::Message(label),
            reach: Reach::Shown,
        }
    }

    /// The keys of the command `id`, which does what the message `label` says while its feature
    /// is shown.
    #[must_use]
    pub const fn command_said(id: &'static str, label: MessageId) -> Self {
        Self {
            keys: Keys::Command(id),
            label: Label::Message(label),
            reach: Reach::Shown,
        }
    }

    /// The keys of the input row `id`, which does what the message `label` says while its
    /// feature is shown.
    #[must_use]
    pub const fn action_said(id: &'static str, label: MessageId) -> Self {
        Self {
            keys: Keys::Action(id),
            label: Label::Message(label),
            reach: Reach::Shown,
        }
    }

    /// The shortcut `binding`, which does `label` while its feature is shown.
    #[must_use]
    pub const fn binding(binding: &'static str, label: &'static str) -> Self {
        Self {
            keys: Keys::Binding(binding),
            label: Label::Text(label),
            reach: Reach::Shown,
        }
    }

    /// The keys of the command `id`, which does `label` while its feature is shown.
    #[must_use]
    pub const fn command(id: &'static str, label: &'static str) -> Self {
        Self {
            keys: Keys::Command(id),
            label: Label::Text(label),
            reach: Reach::Shown,
        }
    }

    /// Every command of the group `name`, each on its own keys, while the feature is shown.
    #[must_use]
    pub const fn commands(name: &'static str, label: &'static str) -> Self {
        Self {
            keys: Keys::Commands(name),
            label: Label::Text(label),
            reach: Reach::Shown,
        }
    }

    /// Every command of the group `name`, each on its own keys, while the feature is shown.
    /// The message `label` names the group's row.
    #[must_use]
    pub const fn commands_said(name: &'static str, label: MessageId) -> Self {
        Self {
            keys: Keys::Commands(name),
            label: Label::Message(label),
            reach: Reach::Shown,
        }
    }

    /// The same shortcut, answered on every screen (`Reach::App`).
    #[must_use]
    pub const fn on_every_screen(self) -> Self {
        Self {
            reach: Reach::App,
            ..self
        }
    }

    /// Whether `chord` presses this shortcut's binding on the Mac if `mac`. Always `false` for
    /// command and action keys, which the app looks up in its lists.
    #[must_use]
    pub fn pressed_by(&self, chord: Chord, mac: bool) -> bool {
        match self.keys {
            Keys::Binding(binding) => Chord::parse(binding, mac) == Some(chord),
            Keys::Command(_) | Keys::Commands(_) | Keys::Action(_) => false,
        }
    }

    /// The words a menu row or tooltip shows for this shortcut's binding on the Mac if `mac`,
    /// such as `Shift+Cmd+B` (`element::describe`). For an input row it is the key the player's
    /// `rebinds` give the row now, so a menu row follows a rebound key; empty for a row with no
    /// key, and for command keys, whose binding the app's list of commands holds.
    #[must_use]
    pub fn describe(
        &self,
        rebinds: &Rebinds<'_>,
        mac: bool,
        say: &dyn Fn(Part<'_>) -> String,
    ) -> String {
        match self.keys {
            Keys::Binding(binding) => describe(binding, mac, say),
            Keys::Action(id) => rebinds
                .keys(id)
                .next()
                .map_or_else(String::new, |key| describe(key, mac, say)),
            Keys::Command(_) | Keys::Commands(_) => String::new(),
        }
    }
}

/// A key that pressed a declared shortcut: the shortcut's index in its feature's list, the key
/// with its modifiers, which platform's bindings it was read by, and whether it is the key's
/// first press rather than a repeat the host sends while it is held. For `Keys::Commands` the
/// feature looks the chord up among its commands itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pressed {
    pub index: usize,
    pub chord: Chord,
    pub mac: bool,
    pub first: bool,
}
