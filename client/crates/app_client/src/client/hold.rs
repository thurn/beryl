//! Full control while a key or button is held, as MTG Arena gives it while Ctrl is down: the
//! input table's `full_control_hold` action (`data/client/input.json`). Its key or button going
//! down turns the hold on and its going up turns it off. While it is on, the stops sent to the
//! session are the saved stops with full control on (`Client::wanted_stops`), and full
//! control's indicator shows. The saved Full Control switch is never changed and nothing is
//! written to the settings file.
//!
//! The hold ends by the same path whether the up is real or one the host makes up when a
//! controller disconnects or the window loses focus. The client also ends a button's hold when
//! it is told the controller disconnected, and any held key or button when the window loses
//! focus, in case the host sends no up. An up for a key or button the client never saw go down,
//! as after a reconnect or once the hold has already ended, is ignored.
//!
//! Neither event puts back an object the player has picked up (`crate::client::pickup`): it
//! stays picked up, so that the player can finish with the keyboard or the mouse. Both drop
//! the right stick's leftover scroll travel (`Client::scroll_stick`), since the host repeats
//! held directions itself and that travel is the only repeat state the client keeps.

use kit_scene::rebinds::Device;
use kit_ui::element::Chord;
use kit_ui::input::{Key, KeyCode, KeyPhase, PadButton, PadEvent};
use vellum_protocol::StopsSetting;

use super::Client;

/// The input table's id of the held action.
pub const ACTION: &str = "full_control_hold";

/// What holds full control on now: the key, the controller button, or both. Each remembers
/// what went down, so that its up ends the hold whatever modifiers are held by then.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hold {
    key: Option<KeyCode>,
    button: Option<PadButton>,
}

impl Hold {
    const fn on(self) -> bool {
        self.key.is_some() || self.button.is_some()
    }
}

impl Client {
    /// Whether the player holds the key or button that gives full control while it is down.
    #[must_use]
    pub fn full_control_held(&self) -> bool {
        self.features.hold.on()
    }

    /// The stops the session is sent: the saved stops, with full control on while it is held.
    pub(super) fn wanted_stops(&self) -> StopsSetting {
        let mut stops = self.settings.stops;
        stops.full_control |= self.full_control_held();
        stops
    }

    /// Takes `key` if it is the held action's key, or the one holding full control now:
    /// down turns the hold on, up turns it off, and a repeat changes nothing. A text field
    /// being edited keeps a down for itself, as it does every other key.
    pub(super) fn hold_key(&mut self, key: Key) -> bool {
        let mut hold = self.features.hold;
        match key.phase {
            KeyPhase::Up if hold.key == Some(key.code) => hold.key = None,
            KeyPhase::Repeat if hold.key == Some(key.code) => return true,
            KeyPhase::Down
                if self.layer.edited_id().is_none()
                    && !self.capturing_input()
                    && self.is_hold_key(key) =>
            {
                hold.key = Some(key.code);
            }
            _ => return false,
        }
        self.set_hold(hold);
        true
    }

    /// Takes a controller event if it is the held action's button going down, or the button
    /// holding full control coming up. A disconnected controller ends the button's hold, and
    /// is left for the other steps too.
    pub(super) fn hold_pad(&mut self, pad: PadEvent) -> bool {
        let mut hold = self.features.hold;
        match pad {
            PadEvent::Up(button) if hold.button == Some(button) => hold.button = None,
            PadEvent::Down(button)
                if !self.capturing_input()
                    && self.rebinds().binding(ACTION, Device::Controller)
                        == Some(button.name()) =>
            {
                hold.button = Some(button);
            }
            PadEvent::Disconnected => {
                hold.button = None;
                self.features.navigation.stick = 0.0;
                self.set_hold(hold);
                return false;
            }
            _ => return false,
        }
        self.set_hold(hold);
        true
    }

    /// Ends any full-control hold when the window loses focus, since key and button ups may go
    /// to another window or not arrive, and drops the right stick's leftover scroll travel.
    pub(super) fn release_held_on_focus_loss(&mut self) {
        self.features.navigation.stick = 0.0;
        self.set_hold(Hold::default());
    }

    /// Whether `key` presses the held action's key. A binding to a key with modifiers, such
    /// as `Shift+H`, matches when those modifiers are held, whatever others are, so that the
    /// hold starts while the player also holds Shift.
    fn is_hold_key(&self, key: Key) -> bool {
        let rebinds = self.rebinds();
        let Some(chord) = (rebinds.binding(ACTION, Device::Keyboard))
            .and_then(|binding| Chord::parse(binding, self.mac()))
        else {
            return false;
        };
        let (want, held) = (chord.modifiers, Chord::of(&key).modifiers);
        chord.key == key.code
            && (!want.shift || held.shift)
            && (!want.control || held.control)
            && (!want.alt || held.alt)
            && (!want.command || held.command)
    }

    /// Stores `hold` and, when that turns full control's hold on or off, sends the stops
    /// again and redraws the screen, so that its indicator follows.
    fn set_hold(&mut self, hold: Hold) {
        let was = self.full_control_held();
        self.features.hold = hold;
        if self.full_control_held() != was {
            self.send_stops();
            self.show_screen();
        }
    }
}
