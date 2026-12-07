//! Maps host controller events to the values declared by the C interface.

use crate::ffi::{
    BERYL_PAD_BUTTON_DOWN, BERYL_PAD_BUTTON_DPAD_DOWN, BERYL_PAD_BUTTON_DPAD_LEFT,
    BERYL_PAD_BUTTON_DPAD_RIGHT, BERYL_PAD_BUTTON_DPAD_UP, BERYL_PAD_BUTTON_EAST,
    BERYL_PAD_BUTTON_LEFT_SHOULDER, BERYL_PAD_BUTTON_LEFT_STICK, BERYL_PAD_BUTTON_LEFT_TRIGGER,
    BERYL_PAD_BUTTON_NORTH, BERYL_PAD_BUTTON_RIGHT_SHOULDER, BERYL_PAD_BUTTON_RIGHT_STICK,
    BERYL_PAD_BUTTON_RIGHT_TRIGGER, BERYL_PAD_BUTTON_SELECT, BERYL_PAD_BUTTON_SOUTH,
    BERYL_PAD_BUTTON_START, BERYL_PAD_BUTTON_UP, BERYL_PAD_BUTTON_WEST, BERYL_PAD_CONNECTED,
    BERYL_PAD_DIRECTION, BERYL_PAD_DIRECTION_DOWN, BERYL_PAD_DIRECTION_LEFT,
    BERYL_PAD_DIRECTION_RIGHT, BERYL_PAD_DIRECTION_UP, BERYL_PAD_DISCONNECTED,
    BERYL_PAD_PHASE_DOWN, BERYL_PAD_PHASE_REPEAT, BERYL_PAD_PHASE_UP, BERYL_PAD_SCROLL,
    BERYL_PAD_STICK_DPAD, BERYL_PAD_STICK_LEFT, BerylPadEvent,
};

/// Whether a navigation action's key or button went down, repeats while held, or came up. The
/// host repeats a held one on its own timer, since the client reads no clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum NavPhase {
    Down = BERYL_PAD_PHASE_DOWN,
    Repeat = BERYL_PAD_PHASE_REPEAT,
    Up = BERYL_PAD_PHASE_UP,
}

/// A game controller event, as the desktop host reads it before the client's bindings map it
/// to a navigation action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PadEvent {
    /// A button went down.
    Down(PadButton),
    /// A button came up.
    Up(PadButton),
    /// The d-pad or the left stick was pushed in a direction, repeats while held there, or was
    /// let go. The host turns stick positions into directions with a dead zone.
    Move(PadMove),
    /// The right stick, which scrolls: logical points to scroll, positive toward the end. The
    /// host works it out from how far the stick is pushed and the time since its last scroll
    /// event, since the client reads no clock.
    Scroll(f32),
    /// A controller was connected.
    Connected,
    /// The controller was disconnected: the client releases anything held by its buttons.
    Disconnected,
}

/// A controller button, named by its position rather than its label, which differs between
/// makers (the south button is A on one and Cross on another).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "Linux has no gilrs source")
)]
pub enum PadButton {
    South = BERYL_PAD_BUTTON_SOUTH,
    East = BERYL_PAD_BUTTON_EAST,
    West = BERYL_PAD_BUTTON_WEST,
    North = BERYL_PAD_BUTTON_NORTH,
    LeftShoulder = BERYL_PAD_BUTTON_LEFT_SHOULDER,
    RightShoulder = BERYL_PAD_BUTTON_RIGHT_SHOULDER,
    LeftTrigger = BERYL_PAD_BUTTON_LEFT_TRIGGER,
    RightTrigger = BERYL_PAD_BUTTON_RIGHT_TRIGGER,
    Start = BERYL_PAD_BUTTON_START,
    Select = BERYL_PAD_BUTTON_SELECT,
    DPadUp = BERYL_PAD_BUTTON_DPAD_UP,
    DPadDown = BERYL_PAD_BUTTON_DPAD_DOWN,
    DPadLeft = BERYL_PAD_BUTTON_DPAD_LEFT,
    DPadRight = BERYL_PAD_BUTTON_DPAD_RIGHT,
    /// Pressing a stick in.
    LeftStick = BERYL_PAD_BUTTON_LEFT_STICK,
    RightStick = BERYL_PAD_BUTTON_RIGHT_STICK,
}

/// A direction from the d-pad or the left stick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadMove {
    pub stick: PadStick,
    pub direction: PadDirection,
    pub phase: NavPhase,
}

/// What gave a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PadStick {
    DPad = BERYL_PAD_STICK_DPAD,
    LeftStick = BERYL_PAD_STICK_LEFT,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PadDirection {
    Up = BERYL_PAD_DIRECTION_UP,
    Down = BERYL_PAD_DIRECTION_DOWN,
    Left = BERYL_PAD_DIRECTION_LEFT,
    Right = BERYL_PAD_DIRECTION_RIGHT,
}

impl From<PadEvent> for BerylPadEvent {
    fn from(event: PadEvent) -> Self {
        let mut wire = Self::default();
        wire.kind = match event {
            PadEvent::Down(button) => {
                wire.control = button as u32;
                BERYL_PAD_BUTTON_DOWN
            }
            PadEvent::Up(button) => {
                wire.control = button as u32;
                BERYL_PAD_BUTTON_UP
            }
            PadEvent::Move(moved) => {
                wire.control = moved.direction as u32;
                wire.stick = moved.stick as u32;
                wire.phase = moved.phase as u32;
                BERYL_PAD_DIRECTION
            }
            PadEvent::Scroll(points) => {
                wire.points = points;
                BERYL_PAD_SCROLL
            }
            PadEvent::Connected => BERYL_PAD_CONNECTED,
            PadEvent::Disconnected => BERYL_PAD_DISCONNECTED,
        };
        wire
    }
}
