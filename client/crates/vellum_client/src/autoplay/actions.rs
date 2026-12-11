//! What the autoplayer does in one tick: the actions, the seeded choice among them, and how each
//! is delivered to the client as device input.

use std::fmt;

use app_client::{Client, Input};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_ui::input::{
    Button, Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers, Nav, NavEvent, NavPhase,
    PadButton, PadDirection, PadEvent, PadMove, PadStick, Pointer, PointerKind, PointerPhase,
};

use super::Target;

/// An action the autoplayer takes in one tick.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    /// Nothing: the clock moves on.
    Wait,
    Press(Target),
    /// The same press delivered twice in one tick, as an impatient double click.
    PressTwice(Target),
    Drag(Target, Target),
    Key(KeyCode),
    /// A navigation event, with no pointer.
    Nav(Nav),
    /// A controller button pressed and let go.
    PadPress(PadButton),
    /// A d-pad or left-stick direction pushed and let go.
    PadMove(PadStick, PadDirection),
    /// Any other controller event: connecting, disconnecting, the right stick.
    Pad(PadEvent),
    /// The controller disconnects while a card is picked up, or while none is.
    Disconnect {
        held: bool,
    },
    /// The controller connects again, with the card picked up before it went still held, or
    /// with none.
    Reconnect {
        held: bool,
    },
    /// A press on the settings button; Escape closes the sheet `SETTINGS_OPEN` ticks later.
    Settings(Target),
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait => write!(f, "wait"),
            Self::Press(target) => write!(f, "press {}", target.locator),
            Self::PressTwice(target) => write!(f, "press twice {}", target.locator),
            Self::Drag(from, to) => write!(f, "drag {} to {}", from.locator, to.locator),
            Self::Key(code) => write!(f, "key {code:?}"),
            Self::Nav(nav) => write!(f, "nav {nav:?}"),
            Self::PadPress(button) => write!(f, "pad press {}", button.name()),
            Self::PadMove(stick, direction) => write!(f, "pad move {stick:?} {direction:?}"),
            Self::Pad(event) => write!(f, "pad {event:?}"),
            Self::Disconnect { held: true } => write!(f, "pad Disconnected with a card held"),
            Self::Disconnect { held: false } => write!(f, "pad Disconnected"),
            Self::Reconnect { held: true } => write!(f, "pad Connected with a card held"),
            Self::Reconnect { held: false } => write!(f, "pad Connected"),
            Self::Settings(target) => write!(f, "settings {}", target.locator),
        }
    }
}

/// A seeded generator of the `SplitMix64` kind: enough for choosing actions, and no dependency.
pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `bound`, which is above 0.
    pub(super) fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % bound as u64).expect("below a usize")
    }

    pub(super) fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
}

/// One action from the seed. The orange button, when there is one, is pressed often enough
/// that games end; the rest share what is left.
pub(super) fn choose(rng: &mut Rng, targets: &[Target]) -> Action {
    let primary: Vec<Target> = targets.iter().filter(|t| t.primary).cloned().collect();
    let cards: Vec<Target> = targets
        .iter()
        .filter(|t| t.role == Role::Card)
        .cloned()
        .collect();
    let settings: Vec<Target> = targets
        .iter()
        .filter(|t| t.role == Role::Button && is_settings(&t.locator))
        .cloned()
        .collect();
    let roll = rng.below(100);
    let chosen = match roll {
        0..40 => rng.pick(&primary).cloned().map(Action::Press),
        40..72 => rng.pick(targets).cloned().map(Action::Press),
        72..80 => rng
            .pick(&cards)
            .cloned()
            .zip(rng.pick(targets).cloned())
            .map(|(from, to)| Action::Drag(from, to)),
        80..88 => {
            let keys = [
                KeyCode::Space,
                KeyCode::Enter,
                KeyCode::Escape,
                KeyCode::Tab,
            ];
            Some(Action::Key(keys[rng.below(keys.len())]))
        }
        88..92 => rng.pick(targets).cloned().map(Action::PressTwice),
        92..94 => rng.pick(&settings).cloned().map(Action::Settings),
        _ => None,
    };
    chosen.unwrap_or(Action::Wait)
}

/// Whether a button's locator names the button that opens the settings sheet: the gear on the
/// desktop and the menu on the phone.
pub(super) fn is_settings(locator: &str) -> bool {
    locator.starts_with("button \"Settings\"") || locator.starts_with("button \"Menu\"")
}

/// Whether a button's locator names the Undo button.
pub(super) fn is_undo(locator: &str) -> bool {
    locator.starts_with("button \"Undo\"")
}

impl Action {
    /// Whether this action presses the Undo button.
    pub(super) fn presses_undo(&self) -> bool {
        match self {
            Self::Press(target) | Self::PressTwice(target) | Self::Drag(_, target) => {
                is_undo(&target.locator)
            }
            _ => false,
        }
    }
}

/// Hands the client the device inputs of `action`.
pub(super) fn deliver(client: &mut Client, action: &Action, touch: bool) {
    let pointer = |phase, position| {
        Input::Device(DeviceInput::Pointer(Pointer {
            id: u8::from(touch),
            kind: if touch {
                PointerKind::Touch
            } else {
                PointerKind::Mouse
            },
            phase,
            position,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        }))
    };
    let press = |client: &mut Client, at: Vec2| {
        if !touch {
            client.handle(pointer(PointerPhase::Move, at));
        }
        client.handle(pointer(PointerPhase::Down, at));
        client.handle(pointer(PointerPhase::Up, at));
    };
    match action {
        Action::Wait => {}
        Action::Press(target) | Action::Settings(target) => press(client, target.at),
        Action::PressTwice(target) => {
            press(client, target.at);
            press(client, target.at);
        }
        Action::Drag(from, to) => {
            if !touch {
                client.handle(pointer(PointerPhase::Move, from.at));
            }
            client.handle(pointer(PointerPhase::Down, from.at));
            client.handle(pointer(PointerPhase::Move, from.at.lerp(to.at, 0.5)));
            client.handle(pointer(PointerPhase::Move, to.at));
            client.handle(pointer(PointerPhase::Up, to.at));
        }
        Action::Nav(action) => {
            for phase in [NavPhase::Down, NavPhase::Up] {
                let event = NavEvent {
                    action: *action,
                    phase,
                };
                client.handle(Input::Device(DeviceInput::Nav(event)));
            }
        }
        Action::PadPress(button) => {
            for event in [PadEvent::Down(*button), PadEvent::Up(*button)] {
                client.handle(Input::Device(DeviceInput::Pad(event)));
            }
        }
        Action::PadMove(stick, direction) => {
            for phase in [NavPhase::Down, NavPhase::Up] {
                let event = PadEvent::Move(PadMove {
                    stick: *stick,
                    direction: *direction,
                    phase,
                });
                client.handle(Input::Device(DeviceInput::Pad(event)));
            }
        }
        Action::Disconnect { .. } => {
            client.handle(Input::Device(DeviceInput::Pad(PadEvent::Disconnected)));
        }
        Action::Reconnect { .. } => {
            client.handle(Input::Device(DeviceInput::Pad(PadEvent::Connected)));
        }
        Action::Pad(event) => client.handle(Input::Device(DeviceInput::Pad(*event))),
        Action::Key(code) => {
            for phase in [KeyPhase::Down, KeyPhase::Up] {
                client.handle(Input::Device(DeviceInput::Key(Key {
                    code: *code,
                    phase,
                    modifiers: Modifiers::default(),
                })));
            }
        }
    }
}
