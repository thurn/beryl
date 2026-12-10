//! The manual table and lobby shortcuts, kept with the other input overrides in settings.
//! The defaults and aliases come from `data/table-commands.json`.

use std::collections::BTreeMap;

use super::commands::{COMMANDS, Command, Scope};
use kit_scene::rebinds::{BindingAction, Device, Overrides, Rebinds};
use kit_ui::element::Chord;
use kit_ui::input::{Key, KeyCode};

/// The input context for manual table commands.
pub const TABLE: &str = "table";
/// The input context for manual lobby commands.
pub const LOBBY: &str = "lobby";

impl BindingAction for Command {
    fn id(&self) -> &str {
        self.id
    }

    fn context(&self) -> &str {
        match self.scope {
            Scope::Table => TABLE,
            Scope::Lobby => LOBBY,
        }
    }

    fn default_binding(&self, device: Device) -> Option<&str> {
        match device {
            Device::Keyboard => self.key.map(|key| key.mac),
            Device::Controller => None,
        }
    }

    fn key_aliases(&self) -> impl Iterator<Item = &str> {
        self.key_aliases.iter().map(|key| key.mac)
    }
}

/// Reads and edits manual shortcuts over the shared input overrides.
#[derive(Clone, Debug)]
pub struct Bindings<'a>(Rebinds<'a, Command>);

impl Bindings<'static> {
    /// The default manual shortcuts.
    #[must_use]
    pub fn new() -> Self {
        Self(Rebinds::new(COMMANDS))
    }
}

impl Default for Bindings<'static> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> Bindings<'a> {
    /// Uses the player's input overrides.
    #[must_use]
    pub fn from_input(input: &'a Overrides) -> Self {
        Self(Rebinds::borrow(COMMANDS, input))
    }

    /// Moves old manual shortcuts into the shared keyboard map. As in older versions,
    /// unreadable keys and unknown commands are dropped. The new map wins if both are present.
    pub fn migrate_legacy(input: &mut Overrides, overrides: BTreeMap<String, Option<String>>) {
        for (id, binding) in overrides {
            let usable = binding.as_deref().is_none_or(|binding| {
                Chord::parse(binding, true).is_some() || Chord::parse(binding, false).is_some()
            });
            if usable && COMMANDS.iter().any(|command| command.id == id) {
                input.keyboard.entry(id).or_insert(binding);
            }
        }
    }

    /// The binding a menu row or the command list shows for `command`.
    #[must_use]
    pub fn get(&self, command: &Command, mac: bool) -> Option<&str> {
        match self.0.overrides().keyboard.get(command.id) {
            Some(binding) => binding.as_deref(),
            None => command.key.map(|key| if mac { key.mac } else { key.other }),
        }
    }

    /// The binding `command` has on `device`: the player's override, or else its default.
    #[must_use]
    pub fn binding(&self, command: &Command, device: Device, mac: bool) -> Option<&str> {
        match device {
            Device::Keyboard => self.get(command, mac),
            Device::Controller => self.0.binding(command.id, Device::Controller),
        }
    }

    /// Every key that gives `command`, including its aliases when it is on its defaults.
    pub fn keys(&self, command: &Command) -> impl Iterator<Item = &str> {
        self.0.keys(command.id)
    }

    /// The command of `context` that `input` on `device` gives, if any.
    #[must_use]
    pub fn owner(&self, context: &str, device: Device, input: &str, mac: bool) -> Option<&str> {
        self.0.owner(context, device, input, mac)
    }

    /// The first table command that answers this chord.
    #[must_use]
    pub fn table_owner(&self, chord: Chord, mac: bool) -> Option<&str> {
        self.0.key_owner(TABLE, chord, mac)
    }

    /// Binds the key to the command and returns the id of the command that lost it, if any.
    pub fn bind(&mut self, command: &Command, binding: &str, mac: bool) -> Option<String> {
        self.bind_device(command, Device::Keyboard, binding, mac)
    }

    /// Binds `binding` on `device` to `command` and returns the id of the command that lost it, if
    /// any.
    pub fn bind_device(
        &mut self,
        command: &Command,
        device: Device,
        binding: &str,
        mac: bool,
    ) -> Option<String> {
        self.0.bind(command.id, device, binding, mac)
    }

    /// Restores the keyboard shortcuts for manual commands, including the lobby.
    pub fn reset(&mut self) {
        self.0.reset_context(TABLE, Device::Keyboard);
        self.0.reset_context(LOBBY, Device::Keyboard);
    }

    /// Takes the updated input overrides for settings to keep.
    #[must_use]
    pub fn into_input(self) -> Overrides {
        self.0.into_overrides()
    }
}

/// The binding a press of `key` makes, written for the Mac if `mac` as the web writes one
/// (`bindingFor`): the modifiers held, in the order Cmd (Meta elsewhere), Ctrl, Option (Alt),
/// Shift, then the key's name. `None` for a key that has no name in a binding, such as a
/// modifier alone.
#[must_use]
pub fn binding_for(key: &Key, mac: bool) -> Option<String> {
    let name = key_name(key.code, mac)?;
    let held = key.modifiers;
    let parts = [
        (held.command, if mac { "Cmd" } else { "Meta" }),
        (held.control, "Ctrl"),
        (held.alt, if mac { "Option" } else { "Alt" }),
        (held.shift, "Shift"),
    ];
    let mut words: Vec<&str> = (parts.iter())
        .filter(|(on, _)| *on)
        .map(|(_, word)| *word)
        .collect();
    words.push(name);
    Some(words.join("+"))
}

/// The name a binding gives the physical key `code` (`nameFor` in shortcuts.ts): its letter
/// or digit, `F1` to `F12`, or the name `Chord::parse` reads back as that key.
fn key_name(code: KeyCode, mac: bool) -> Option<&'static str> {
    use KeyCode::{
        A, ArrowDown, ArrowLeft, ArrowRight, ArrowUp, B, Back, Backslash, Backspace, BracketLeft,
        BracketRight, C, Comma, Control, D, Delete, Digit0, Digit1, Digit2, Digit3, Digit4, Digit5,
        Digit6, Digit7, Digit8, Digit9, E, End, Enter, Equal, Escape, F, F1, F2, F3, F4, F5, F6,
        F7, F8, F9, F10, F11, F12, G, H, Home, I, J, K, L, M, Minus, N, O, P, PageDown, PageUp,
        Period, Q, R, S, Slash, Space, T, Tab, U, V, W, X, Y, Z,
    };
    use KeyCode::{
        Alt, Backquote, Command, Insert, Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5,
        Numpad6, Numpad7, Numpad8, Numpad9, NumpadAdd, NumpadDecimal, NumpadDivide, NumpadMultiply,
        NumpadSubtract, Quote, Semicolon, Shift,
    };
    Some(match code {
        A => "A",
        B => "B",
        C => "C",
        D => "D",
        E => "E",
        F => "F",
        G => "G",
        H => "H",
        I => "I",
        J => "J",
        K => "K",
        L => "L",
        M => "M",
        N => "N",
        O => "O",
        P => "P",
        Q => "Q",
        R => "R",
        S => "S",
        T => "T",
        U => "U",
        V => "V",
        W => "W",
        X => "X",
        Y => "Y",
        Z => "Z",
        Digit0 => "0",
        Digit1 => "1",
        Digit2 => "2",
        Digit3 => "3",
        Digit4 => "4",
        Digit5 => "5",
        Digit6 => "6",
        Digit7 => "7",
        Digit8 => "8",
        Digit9 => "9",
        F1 => "F1",
        F2 => "F2",
        F3 => "F3",
        F4 => "F4",
        F5 => "F5",
        F6 => "F6",
        F7 => "F7",
        F8 => "F8",
        F9 => "F9",
        F10 => "F10",
        F11 => "F11",
        F12 => "F12",
        Space => "Space",
        Tab => "Tab",
        Escape => "Escape",
        Enter => "Return",
        // The Mac's key labeled Delete is the physical Backspace key.
        Backspace if mac => "Delete",
        Delete if mac => "ForwardDelete",
        Backspace => "Backspace",
        Delete => "Delete",
        ArrowUp => "ArrowUp",
        ArrowDown => "ArrowDown",
        ArrowLeft => "ArrowLeft",
        ArrowRight => "ArrowRight",
        Home => "Home",
        End => "End",
        PageUp => "PageUp",
        PageDown => "PageDown",
        Minus => "−",
        Equal => "=",
        Comma => ",",
        Period => ".",
        Slash => "/",
        BracketLeft => "[",
        BracketRight => "]",
        Backslash => "\\",
        Semicolon | Quote | Backquote | Insert | Numpad0 | Numpad1 | Numpad2 | Numpad3
        | Numpad4 | Numpad5 | Numpad6 | Numpad7 | Numpad8 | Numpad9 | NumpadAdd
        | NumpadSubtract | NumpadMultiply | NumpadDivide | NumpadDecimal => {
            return extra_key_name(code);
        }
        // The phone's back button has no name in a binding. Nor has a modifier key alone, so
        // that capturing a binding such as `Ctrl+Z` waits for the key pressed with the modifier.
        Back | Control | Shift | Alt | Command => return None,
    })
}

/// The names of the punctuation, Insert and keypad keys that the manual table does not bind but a
/// player's own bindings can.
fn extra_key_name(code: KeyCode) -> Option<&'static str> {
    use KeyCode::{
        Backquote, Insert, Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7,
        Numpad8, Numpad9, NumpadAdd, NumpadDecimal, NumpadDivide, NumpadMultiply, NumpadSubtract,
        Quote, Semicolon,
    };
    Some(match code {
        Semicolon => ";",
        Quote => "'",
        Backquote => "`",
        Insert => "Insert",
        Numpad0 => "Numpad0",
        Numpad1 => "Numpad1",
        Numpad2 => "Numpad2",
        Numpad3 => "Numpad3",
        Numpad4 => "Numpad4",
        Numpad5 => "Numpad5",
        Numpad6 => "Numpad6",
        Numpad7 => "Numpad7",
        Numpad8 => "Numpad8",
        Numpad9 => "Numpad9",
        NumpadAdd => "NumpadAdd",
        NumpadSubtract => "NumpadSubtract",
        NumpadMultiply => "NumpadMultiply",
        NumpadDivide => "NumpadDivide",
        NumpadDecimal => "NumpadDecimal",
        _ => return None,
    })
}
