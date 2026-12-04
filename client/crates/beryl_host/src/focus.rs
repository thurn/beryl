//! Window focus state and held-input release for the desktop host.
//!
//! Only the foreground window receives controller input. When the window loses focus, any keys,
//! controller buttons or held directions still down are released with synthetic up events so
//! nothing stays stuck held while the player works in another window.

use app_client::Input;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Key, KeyCode, KeyPhase, Modifiers, NavPhase, PadButton, PadDirection, PadEvent, PadMove,
    PadStick,
};

/// Tracks whether the desktop window is focused and which keys and controller inputs are held.
#[derive(Clone, Debug)]
pub struct Focus {
    focused: bool,
    held_keys: Vec<KeyCode>,
    held_buttons: Vec<PadButton>,
    /// Currently held direction for `[PadStick::DPad, PadStick::LeftStick]`.
    held_moves: [Option<PadDirection>; 2],
}

impl Focus {
    #[must_use]
    pub fn new(focused: bool) -> Self {
        Self {
            focused,
            held_keys: Vec::new(),
            held_buttons: Vec::new(),
            held_moves: [None, None],
        }
    }

    #[must_use]
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Records a key input that the host is about to forward to the client.
    pub fn note_key(&mut self, input: &Input) {
        let Input::Device(DeviceInput::Key(key)) = input else {
            return;
        };
        match key.phase {
            KeyPhase::Down | KeyPhase::Repeat => {
                if !self.held_keys.contains(&key.code) {
                    self.held_keys.push(key.code);
                }
            }
            KeyPhase::Up => {
                self.held_keys.retain(|code| *code != key.code);
            }
        }
    }

    /// Filters an inbox `Input` against the window's focus state and updates held controller
    /// state. Returns `None` for controller events arriving while the window is unfocused.
    pub fn accept(&mut self, input: Input) -> Option<Input> {
        let Input::Device(DeviceInput::Pad(pad)) = &input else {
            return Some(input);
        };
        if !self.focused {
            return None;
        }
        match *pad {
            PadEvent::Down(button) => {
                if !self.held_buttons.contains(&button) {
                    self.held_buttons.push(button);
                }
            }
            PadEvent::Up(button) => {
                self.held_buttons.retain(|held| *held != button);
            }
            PadEvent::Move(moved) => {
                let slot = &mut self.held_moves[stick_index(moved.stick)];
                match moved.phase {
                    NavPhase::Down | NavPhase::Repeat => *slot = Some(moved.direction),
                    NavPhase::Up => {
                        if *slot == Some(moved.direction) {
                            *slot = None;
                        }
                    }
                }
            }
            PadEvent::Scroll(_) | PadEvent::Connected | PadEvent::Disconnected => {}
        }
        Some(input)
    }

    /// Updates the window's focus state. On focus loss, returns synthetic up events for every
    /// held key, controller button and held direction, and clears the held sets.
    pub fn set_focused(&mut self, focused: bool) -> Vec<Input> {
        self.focused = focused;
        if focused {
            return Vec::new();
        }
        let mut releases = Vec::with_capacity(self.held_keys.len() + self.held_buttons.len() + 2);
        for code in self.held_keys.drain(..) {
            releases.push(Input::Device(DeviceInput::Key(Key {
                code,
                phase: KeyPhase::Up,
                modifiers: Modifiers::default(),
            })));
        }
        for button in self.held_buttons.drain(..) {
            releases.push(Input::Device(DeviceInput::Pad(PadEvent::Up(button))));
        }
        for (index, stick) in [(0, PadStick::DPad), (1, PadStick::LeftStick)] {
            if let Some(direction) = self.held_moves[index].take() {
                releases.push(Input::Device(DeviceInput::Pad(PadEvent::Move(PadMove {
                    stick,
                    direction,
                    phase: NavPhase::Up,
                }))));
            }
        }
        releases
    }
}

fn stick_index(stick: PadStick) -> usize {
    match stick {
        PadStick::DPad => 0,
        PadStick::LeftStick => 1,
    }
}
