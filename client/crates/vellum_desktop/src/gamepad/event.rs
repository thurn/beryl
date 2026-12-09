//! Maps host controller events to the values declared by the C interface.

use crate::ffi::{
    VELLUM_PAD_BUTTON_DOWN, VELLUM_PAD_BUTTON_DPAD_DOWN, VELLUM_PAD_BUTTON_DPAD_LEFT,
    VELLUM_PAD_BUTTON_DPAD_RIGHT, VELLUM_PAD_BUTTON_DPAD_UP, VELLUM_PAD_BUTTON_EAST,
    VELLUM_PAD_BUTTON_LEFT_SHOULDER, VELLUM_PAD_BUTTON_LEFT_STICK, VELLUM_PAD_BUTTON_LEFT_TRIGGER,
    VELLUM_PAD_BUTTON_NORTH, VELLUM_PAD_BUTTON_RIGHT_SHOULDER, VELLUM_PAD_BUTTON_RIGHT_STICK,
    VELLUM_PAD_BUTTON_RIGHT_TRIGGER, VELLUM_PAD_BUTTON_SELECT, VELLUM_PAD_BUTTON_SOUTH,
    VELLUM_PAD_BUTTON_START, VELLUM_PAD_BUTTON_UP, VELLUM_PAD_BUTTON_WEST, VELLUM_PAD_CONNECTED,
    VELLUM_PAD_DIRECTION, VELLUM_PAD_DIRECTION_DOWN, VELLUM_PAD_DIRECTION_LEFT,
    VELLUM_PAD_DIRECTION_RIGHT, VELLUM_PAD_DIRECTION_UP, VELLUM_PAD_DISCONNECTED,
    VELLUM_PAD_PHASE_DOWN, VELLUM_PAD_PHASE_REPEAT, VELLUM_PAD_PHASE_UP, VELLUM_PAD_SCROLL,
    VELLUM_PAD_STICK_DPAD, VELLUM_PAD_STICK_LEFT, VellumPadEvent,
};

/// Whether a navigation action's key or button went down, repeats while held, or came up. The
/// host repeats a held one on its own timer, since the client reads no clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum NavPhase {
    Down = VELLUM_PAD_PHASE_DOWN,
    Repeat = VELLUM_PAD_PHASE_REPEAT,
    Up = VELLUM_PAD_PHASE_UP,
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
    South = VELLUM_PAD_BUTTON_SOUTH,
    East = VELLUM_PAD_BUTTON_EAST,
    West = VELLUM_PAD_BUTTON_WEST,
    North = VELLUM_PAD_BUTTON_NORTH,
    LeftShoulder = VELLUM_PAD_BUTTON_LEFT_SHOULDER,
    RightShoulder = VELLUM_PAD_BUTTON_RIGHT_SHOULDER,
    LeftTrigger = VELLUM_PAD_BUTTON_LEFT_TRIGGER,
    RightTrigger = VELLUM_PAD_BUTTON_RIGHT_TRIGGER,
    Start = VELLUM_PAD_BUTTON_START,
    Select = VELLUM_PAD_BUTTON_SELECT,
    DPadUp = VELLUM_PAD_BUTTON_DPAD_UP,
    DPadDown = VELLUM_PAD_BUTTON_DPAD_DOWN,
    DPadLeft = VELLUM_PAD_BUTTON_DPAD_LEFT,
    DPadRight = VELLUM_PAD_BUTTON_DPAD_RIGHT,
    /// Pressing a stick in.
    LeftStick = VELLUM_PAD_BUTTON_LEFT_STICK,
    RightStick = VELLUM_PAD_BUTTON_RIGHT_STICK,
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
    DPad = VELLUM_PAD_STICK_DPAD,
    LeftStick = VELLUM_PAD_STICK_LEFT,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PadDirection {
    Up = VELLUM_PAD_DIRECTION_UP,
    Down = VELLUM_PAD_DIRECTION_DOWN,
    Left = VELLUM_PAD_DIRECTION_LEFT,
    Right = VELLUM_PAD_DIRECTION_RIGHT,
}

impl From<PadEvent> for VellumPadEvent {
    fn from(event: PadEvent) -> Self {
        let mut wire = Self::default();
        wire.kind = match event {
            PadEvent::Down(button) => {
                wire.control = button as u32;
                VELLUM_PAD_BUTTON_DOWN
            }
            PadEvent::Up(button) => {
                wire.control = button as u32;
                VELLUM_PAD_BUTTON_UP
            }
            PadEvent::Move(moved) => {
                wire.control = moved.direction as u32;
                wire.stick = moved.stick as u32;
                wire.phase = moved.phase as u32;
                VELLUM_PAD_DIRECTION
            }
            PadEvent::Scroll(points) => {
                wire.points = points;
                VELLUM_PAD_SCROLL
            }
            PadEvent::Connected => VELLUM_PAD_CONNECTED,
            PadEvent::Disconnected => VELLUM_PAD_DISCONNECTED,
        };
        wire
    }
}
