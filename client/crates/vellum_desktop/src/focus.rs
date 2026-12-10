//! Releases held keys and controller controls when the desktop window loses focus.

use crate::ffi::{VELLUM_FOCUSED, VELLUM_KEY_UP, VELLUM_UNFOCUSED, VellumKey, VellumKeyCode};
use crate::gamepad::{NavPhase, PadButton, PadEvent, PadMove, PadStick};

pub struct Focus {
    focused: bool,
    keys: Vec<u32>,
    /// The usages of held physical keys, for a library that takes `vellum_client_key_code`.
    usages: Vec<u32>,
    buttons: Vec<PadButton>,
    moves: [Option<PadMove>; 2],
}

pub struct Change {
    pub lifecycle: u32,
    pub keys: Vec<VellumKey>,
    /// The releases to send through `vellum_client_key_code`, the same function that sent the
    /// presses.
    pub key_codes: Vec<VellumKeyCode>,
    pub pad: Vec<PadEvent>,
}

impl Focus {
    pub fn new(focused: bool) -> Self {
        Self {
            focused,
            keys: Vec::new(),
            usages: Vec::new(),
            buttons: Vec::new(),
            moves: [None; 2],
        }
    }

    pub fn lifecycle(&self) -> u32 {
        if self.focused {
            VELLUM_FOCUSED
        } else {
            VELLUM_UNFOCUSED
        }
    }

    pub fn note_key(&mut self, key: VellumKey) {
        if key.phase == VELLUM_KEY_UP {
            self.keys.retain(|&code| key.code != code);
        } else if !self.keys.contains(&key.code) {
            self.keys.push(key.code);
        }
    }

    pub fn note_key_code(&mut self, key: VellumKeyCode) {
        if key.phase == VELLUM_KEY_UP {
            self.usages.retain(|&usage| key.usage != usage);
        } else if !self.usages.contains(&key.usage) {
            self.usages.push(key.usage);
        }
    }

    pub fn accept(&mut self, event: PadEvent) -> bool {
        if !self.focused {
            return false;
        }
        match event {
            PadEvent::Down(button) => {
                if !self.buttons.contains(&button) {
                    self.buttons.push(button);
                }
            }
            PadEvent::Up(button) => self.buttons.retain(|held| *held != button),
            PadEvent::Move(moved) => {
                let index = match moved.stick {
                    PadStick::DPad => 0,
                    PadStick::LeftStick => 1,
                };
                let slot = &mut self.moves[index];
                match moved.phase {
                    NavPhase::Down | NavPhase::Repeat => *slot = Some(moved),
                    NavPhase::Up if slot.is_some_and(|held| held.direction == moved.direction) => {
                        *slot = None;
                    }
                    NavPhase::Up => {}
                }
            }
            PadEvent::Connected | PadEvent::Disconnected | PadEvent::Scroll(_) => {}
        }
        true
    }

    pub fn change(&mut self, focused: bool) -> Change {
        self.focused = focused;
        let mut change = Change {
            lifecycle: self.lifecycle(),
            keys: Vec::new(),
            key_codes: Vec::new(),
            pad: Vec::new(),
        };
        if !focused {
            change
                .keys
                .extend(self.keys.drain(..).map(|code| VellumKey {
                    code,
                    phase: VELLUM_KEY_UP,
                    modifiers: 0,
                }));
            change
                .key_codes
                .extend(self.usages.drain(..).map(|usage| VellumKeyCode {
                    usage,
                    phase: VELLUM_KEY_UP,
                    modifiers: 0,
                }));
            change.pad.extend(self.buttons.drain(..).map(PadEvent::Up));
            change
                .pad
                .extend(self.moves.iter_mut().filter_map(Option::take).map(|moved| {
                    PadEvent::Move(PadMove {
                        phase: NavPhase::Up,
                        ..moved
                    })
                }));
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::{VELLUM_KEY_A, VELLUM_KEY_DOWN};
    use crate::gamepad::PadDirection;

    #[test]
    fn loss_sends_the_background_lifecycle_and_releases_held_inputs() {
        let mut focus = Focus::new(true);
        focus.note_key(VellumKey {
            code: VELLUM_KEY_A,
            phase: VELLUM_KEY_DOWN,
            modifiers: 0,
        });
        assert!(focus.accept(PadEvent::Down(PadButton::South)));
        let moved = PadMove {
            stick: PadStick::LeftStick,
            direction: PadDirection::Left,
            phase: NavPhase::Down,
        };
        assert!(focus.accept(PadEvent::Move(moved)));

        let lost = focus.change(false);
        assert_eq!(lost.lifecycle, VELLUM_UNFOCUSED);
        assert_eq!(
            lost.keys,
            [VellumKey {
                code: VELLUM_KEY_A,
                phase: VELLUM_KEY_UP,
                modifiers: 0
            }]
        );
        assert_eq!(
            lost.pad,
            [
                PadEvent::Up(PadButton::South),
                PadEvent::Move(PadMove {
                    phase: NavPhase::Up,
                    ..moved
                })
            ]
        );
        assert!(!focus.accept(PadEvent::Down(PadButton::South)));
        assert!(focus.change(false).pad.is_empty());
        assert_eq!(focus.change(true).lifecycle, VELLUM_FOCUSED);
        assert!(focus.accept(PadEvent::Down(PadButton::South)));
    }
}
