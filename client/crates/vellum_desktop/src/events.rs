//! Turns winit's window events into the library's events: `VellumPointer`, `VellumKey`, typed and
//! composed text, and the window's new size. Ported from the developer host's `Translator`
//! (`vellum_host/src/events.rs`). Pointer positions become logical points from the window's top
//! left. A key is mapped by its physical position, so a binding stays on the same key under any
//! keyboard layout, and a key Vellum does not bind is dropped. The host tracks the modifier keys,
//! because each event carries them.

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

use crate::ffi::{
    VELLUM_ALT, VELLUM_BUTTON_BACK, VELLUM_BUTTON_FORWARD, VELLUM_BUTTON_MIDDLE,
    VELLUM_BUTTON_NONE, VELLUM_BUTTON_PRIMARY, VELLUM_BUTTON_SECONDARY, VELLUM_COMMAND,
    VELLUM_CONTROL, VELLUM_KEY_A, VELLUM_KEY_ARROW_DOWN, VELLUM_KEY_ARROW_LEFT,
    VELLUM_KEY_ARROW_RIGHT, VELLUM_KEY_ARROW_UP, VELLUM_KEY_BACK, VELLUM_KEY_BACKSLASH,
    VELLUM_KEY_BACKSPACE, VELLUM_KEY_BRACKET_LEFT, VELLUM_KEY_BRACKET_RIGHT, VELLUM_KEY_COMMA,
    VELLUM_KEY_CONTROL, VELLUM_KEY_DELETE, VELLUM_KEY_DIGIT0, VELLUM_KEY_DOWN, VELLUM_KEY_END,
    VELLUM_KEY_ENTER, VELLUM_KEY_EQUAL, VELLUM_KEY_ESCAPE, VELLUM_KEY_F1, VELLUM_KEY_F2,
    VELLUM_KEY_F3, VELLUM_KEY_F4, VELLUM_KEY_F5, VELLUM_KEY_F6, VELLUM_KEY_F7, VELLUM_KEY_F8,
    VELLUM_KEY_F9, VELLUM_KEY_F10, VELLUM_KEY_F12, VELLUM_KEY_HOME, VELLUM_KEY_MINUS,
    VELLUM_KEY_PAGE_DOWN, VELLUM_KEY_PAGE_UP, VELLUM_KEY_PERIOD, VELLUM_KEY_REPEAT,
    VELLUM_KEY_SLASH, VELLUM_KEY_SPACE, VELLUM_KEY_TAB, VELLUM_KEY_UP, VELLUM_PHASE_CANCEL,
    VELLUM_PHASE_DOWN, VELLUM_PHASE_LEAVE, VELLUM_PHASE_MAGNIFY, VELLUM_PHASE_MOVE,
    VELLUM_PHASE_ROTATE, VELLUM_PHASE_UP, VELLUM_PHASE_WHEEL, VELLUM_POINTER_MOUSE,
    VELLUM_POINTER_TOUCH, VELLUM_SHIFT, VELLUM_WHEEL_LINES, VELLUM_WHEEL_PIXELS, VellumKey,
    VellumKeyCode, VellumPointer,
};

/// One thing to tell the library.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A pointer event (`vellum_client_pointer`).
    Pointer(VellumPointer),
    /// A wheel turn, with its unit: `VELLUM_WHEEL_LINES` or `VELLUM_WHEEL_PIXELS`
    /// (`vellum_client_pointer_wheel`).
    Wheel(VellumPointer, u32),
    /// A key (`vellum_client_key`).
    Key(VellumKey),
    /// A physical key (`vellum_client_key_code`), sent in place of `Key` to a library that
    /// exports that function.
    KeyCode(VellumKeyCode),
    /// Typed or committed text, inserted at the caret (`vellum_client_text_insert`).
    Insert(String),
    /// The text an input method is composing; empty ends it (`vellum_client_text_preedit`).
    Preedit(String),
    /// A file dropped on the window, with the pointer's position in logical points
    /// (`vellum_client_file_dropped`).
    FileDropped(std::path::PathBuf, (f32, f32)),
    /// The window gained or lost focus.
    Focused(bool),
    /// The window's size or scale changed (`vellum_client_surface_window`).
    Surface,
}

/// The mouse's pointer id. Fingers count from 1.
const MOUSE: u32 = 0;

/// What the translator remembers between events: the window's size and scale, where the mouse
/// is, which mouse buttons and modifier keys are held, and whether the host reads the pointer's
/// position from the system while a button is held.
#[derive(Clone, Copy, Debug)]
pub struct Translator {
    size: PhysicalSize<u32>,
    scale: f64,
    /// The mouse's position in its last event, in logical points. A press, release or wheel
    /// turn happens here.
    cursor: (f32, f32),
    /// Where the library was last told the mouse is, in logical points.
    told: (f32, f32),
    /// The mouse buttons held, one bit each for the primary, secondary, middle, back and forward
    /// button.
    held: u8,
    /// Whether the host reads the pointer's position from the system (`sampled`) while a
    /// button is held. Then a move event during a drag tells the library nothing itself.
    sampling: bool,
    /// The `VELLUM_SHIFT`, `CONTROL`, `ALT` and `COMMAND` bits held.
    modifiers: u32,
}

impl Translator {
    /// A translator for a window of `size` physical pixels at `scale` pixels per point.
    pub fn new(size: PhysicalSize<u32>, scale: f64) -> Self {
        Self {
            size,
            scale,
            cursor: (0.0, 0.0),
            told: (0.0, 0.0),
            held: 0,
            sampling: false,
            modifiers: 0,
        }
    }

    /// Has the library follow the pointer's position as the host reads it from the system
    /// (`sampled`) while a mouse button is held, rather than as move events give it. On macOS
    /// the move events of a drag can reach the app up to a tenth of a second late and then all
    /// at once, while the cursor itself moves on time.
    #[cfg_attr(
        all(not(target_os = "macos"), not(test)),
        expect(dead_code, reason = "macOS only")
    )]
    pub fn sample_while_held(&mut self) {
        self.sampling = true;
    }

    /// The move for the pointer the host read from the system at `position`, when a mouse
    /// button is held and the library was told some other position; otherwise none.
    #[cfg_attr(
        all(not(target_os = "macos"), not(test)),
        expect(dead_code, reason = "macOS only")
    )]
    pub fn sampled(&mut self, position: PhysicalPosition<f64>) -> Option<Event> {
        let position = self.logical(position);
        if !self.sampling || self.held == 0 || position == self.told {
            return None;
        }
        self.told = position;
        Some(Event::Pointer(self.pointer(
            VELLUM_PHASE_MOVE,
            VELLUM_BUTTON_NONE,
            position,
        )))
    }

    /// The event for `event`, if it is one the library takes. Key events go through `key`,
    /// because winit's key event cannot be built outside winit.
    pub fn window_event(&mut self, event: &WindowEvent) -> Option<Event> {
        match event {
            WindowEvent::Focused(focused) => Some(Event::Focused(*focused)),
            WindowEvent::Resized(size) => {
                self.size = *size;
                Some(Event::Surface)
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor;
                Some(Event::Surface)
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = self.logical(*position);
                if self.sampling && self.held != 0 {
                    // The host follows this event with the position it reads from the system.
                    return None;
                }
                Some(self.mouse(VELLUM_PHASE_MOVE, VELLUM_BUTTON_NONE))
            }
            WindowEvent::CursorLeft { .. } => {
                Some(self.mouse(VELLUM_PHASE_LEAVE, VELLUM_BUTTON_NONE))
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (button, bit) = match button {
                    MouseButton::Left => (VELLUM_BUTTON_PRIMARY, 1),
                    MouseButton::Right => (VELLUM_BUTTON_SECONDARY, 2),
                    MouseButton::Middle => (VELLUM_BUTTON_MIDDLE, 4),
                    MouseButton::Back => (VELLUM_BUTTON_BACK, 8),
                    MouseButton::Forward => (VELLUM_BUTTON_FORWARD, 16),
                    MouseButton::Other(_) => return None,
                };
                let phase = match state {
                    ElementState::Pressed => {
                        self.held |= bit;
                        VELLUM_PHASE_DOWN
                    }
                    ElementState::Released => {
                        self.held &= !bit;
                        VELLUM_PHASE_UP
                    }
                };
                Some(self.mouse(phase, button))
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // The wheel goes in the unit the system reports; the library scales lines.
                let ((x, y), unit) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => ((*x, *y), VELLUM_WHEEL_LINES),
                    MouseScrollDelta::PixelDelta(position) => {
                        (self.logical(*position), VELLUM_WHEEL_PIXELS)
                    }
                };
                let Event::Pointer(mut pointer) =
                    self.mouse(VELLUM_PHASE_WHEEL, VELLUM_BUTTON_NONE)
                else {
                    unreachable!("a mouse event is a pointer")
                };
                pointer.wheel_x = x;
                pointer.wheel_y = y;
                Some(Event::Wheel(pointer, unit))
            }
            WindowEvent::PinchGesture { delta, .. } => {
                Some(self.gesture(VELLUM_PHASE_MAGNIFY, *delta as f32))
            }
            WindowEvent::RotationGesture { delta, .. } => {
                Some(self.gesture(VELLUM_PHASE_ROTATE, *delta))
            }
            WindowEvent::DroppedFile(path) => Some(Event::FileDropped(path.clone(), self.cursor)),
            WindowEvent::Touch(touch) => Some(self.touch(touch.id, touch.phase, touch.location)),
            WindowEvent::Ime(ime) => ime_event(ime),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifier_bits(modifiers.state());
                None
            }
            _ => None,
        }
    }

    /// The event for a key at physical position `key` going down, repeating or up.
    pub fn key(&self, key: PhysicalKey, state: ElementState, repeat: bool) -> Option<Event> {
        let PhysicalKey::Code(code) = key else {
            return None;
        };
        Some(Event::Key(VellumKey {
            code: key_code(code)?,
            phase: key_phase(state, repeat),
            modifiers: self.modifiers,
        }))
    }

    /// The event for a key at physical position `key` going down, repeating or up, as its USB
    /// HID usage (`vellum_client_key_code`). A key with no usage on the keyboard page, such as
    /// the browser's Back key, falls back to [`Translator::key`]'s code.
    pub fn key_code(&self, key: PhysicalKey, state: ElementState, repeat: bool) -> Option<Event> {
        let PhysicalKey::Code(code) = key else {
            return None;
        };
        let Some(usage) = hid_usage(code) else {
            return self.key(key, state, repeat);
        };
        Some(Event::KeyCode(VellumKeyCode {
            usage,
            phase: key_phase(state, repeat),
            modifiers: self.modifiers,
        }))
    }

    /// The text a key press types, if it types any. A chord with Control or Command types
    /// nothing, nor does a key whose text is a control character, such as Return's or
    /// Backspace's. While an input method is on, macOS sends typed text as `Ime::Commit`
    /// instead, and no key event types it.
    pub fn typed(&self, text: Option<&str>, state: ElementState) -> Option<Event> {
        let text = text?;
        let chord = self.modifiers & (VELLUM_CONTROL | VELLUM_COMMAND) != 0;
        if state != ElementState::Pressed || chord || text.chars().any(char::is_control) {
            return None;
        }
        Some(Event::Insert(text.to_owned()))
    }

    /// The event for finger `id` touching, moving or lifting at `location`.
    pub fn touch(&self, id: u64, phase: TouchPhase, location: PhysicalPosition<f64>) -> Event {
        let (phase, button) = match phase {
            TouchPhase::Started => (VELLUM_PHASE_DOWN, VELLUM_BUTTON_PRIMARY),
            TouchPhase::Moved => (VELLUM_PHASE_MOVE, VELLUM_BUTTON_NONE),
            TouchPhase::Ended => (VELLUM_PHASE_UP, VELLUM_BUTTON_PRIMARY),
            TouchPhase::Cancelled => (VELLUM_PHASE_CANCEL, VELLUM_BUTTON_NONE),
        };
        let (x, y) = self.logical(location);
        Event::Pointer(VellumPointer {
            // Fingers are numbered from 1 in the order winit numbers them, wrapping past 255.
            id: (id % 255) as u32 + 1,
            kind: VELLUM_POINTER_TOUCH,
            phase,
            x,
            y,
            button,
            wheel_x: 0.0,
            wheel_y: 0.0,
            modifiers: self.modifiers,
        })
    }

    /// Reads size and scale together after a display move.
    pub fn update_surface(&mut self, size: PhysicalSize<u32>, scale: f64) {
        self.size = size;
        self.scale = scale;
    }

    /// The window's size in physical pixels.
    pub fn size(&self) -> PhysicalSize<u32> {
        self.size
    }

    /// The window's pixels per point.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The `VELLUM_SHIFT`, `CONTROL`, `ALT` and `COMMAND` bits held.
    pub fn modifiers(&self) -> u32 {
        self.modifiers
    }

    fn logical(&self, position: PhysicalPosition<f64>) -> (f32, f32) {
        let position = position.to_logical::<f32>(self.scale);
        (position.x, position.y)
    }

    /// A pinch or rotation at the mouse's last position, carrying `amount` in `wheel_x`.
    fn gesture(&mut self, phase: u32, amount: f32) -> Event {
        let Event::Pointer(mut pointer) = self.mouse(phase, VELLUM_BUTTON_NONE) else {
            unreachable!("a mouse event is a pointer")
        };
        pointer.wheel_x = amount;
        Event::Pointer(pointer)
    }

    /// A mouse event at the position of the mouse's last event.
    fn mouse(&mut self, phase: u32, button: u32) -> Event {
        self.told = self.cursor;
        Event::Pointer(self.pointer(phase, button, self.cursor))
    }

    fn pointer(&self, phase: u32, button: u32, (x, y): (f32, f32)) -> VellumPointer {
        VellumPointer {
            id: MOUSE,
            kind: VELLUM_POINTER_MOUSE,
            phase,
            x,
            y,
            button,
            wheel_x: 0.0,
            wheel_y: 0.0,
            modifiers: self.modifiers,
        }
    }
}

/// The event for an input method's event: the text it is composing, shown at the edited
/// field's caret, and the text it commits, inserted there. Turning the method off ends any
/// composing.
fn ime_event(ime: &Ime) -> Option<Event> {
    Some(match ime {
        Ime::Commit(text) => Event::Insert(text.clone()),
        Ime::Preedit(text, _) => Event::Preedit(text.clone()),
        Ime::Disabled => Event::Preedit(String::new()),
        Ime::Enabled => return None,
    })
}

/// The modifier keys as `VELLUM_` bits. The command key is the Mac's ⌘ and the Windows key
/// elsewhere, which winit both call "super".
pub fn modifier_bits(state: ModifiersState) -> u32 {
    [
        (state.shift_key(), VELLUM_SHIFT),
        (state.control_key(), VELLUM_CONTROL),
        (state.alt_key(), VELLUM_ALT),
        (state.super_key(), VELLUM_COMMAND),
    ]
    .into_iter()
    .filter_map(|(held, bit)| held.then_some(bit))
    .sum()
}

/// Whether a key press leaves or re-enters fullscreen: F11, or ⌃⌘F on macOS. The library never
/// sees it.
pub fn is_fullscreen_key(key: PhysicalKey, modifiers: u32) -> bool {
    let chord = VELLUM_CONTROL | VELLUM_COMMAND;
    match key {
        PhysicalKey::Code(KeyCode::F11) => true,
        PhysicalKey::Code(KeyCode::KeyF) => cfg!(target_os = "macos") && modifiers & chord == chord,
        _ => false,
    }
}

/// `VELLUM_KEY_DOWN`, `REPEAT` or `UP` for a key event.
fn key_phase(state: ElementState, repeat: bool) -> u32 {
    match (state, repeat) {
        (ElementState::Pressed, false) => VELLUM_KEY_DOWN,
        (ElementState::Pressed, true) => VELLUM_KEY_REPEAT,
        (ElementState::Released, _) => VELLUM_KEY_UP,
    }
}

/// The USB HID usage, on the keyboard page (0x07), of the key at a physical position, or
/// `None` for a key that page has no usage for (media keys, Fn, the browser's Back key).
/// F11 has its usage, 0x44, though `is_fullscreen_key` takes the key first.
pub fn hid_usage(code: KeyCode) -> Option<u32> {
    use KeyCode::{
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18, F19, F20,
        F21, F22, F23, F24, KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL,
        KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    };
    // Each run of keys has consecutive usages: letters from 0x04, digits 1 to 9 then 0 from
    // 0x1E, F1 to F12 from 0x3A, the keypad's 1 to 9 then 0 from 0x59 and F13 to F24 from 0x68.
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
    ];
    const FUNCTION: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    const PAD_DIGITS: [KeyCode; 10] = [
        KeyCode::Numpad1,
        KeyCode::Numpad2,
        KeyCode::Numpad3,
        KeyCode::Numpad4,
        KeyCode::Numpad5,
        KeyCode::Numpad6,
        KeyCode::Numpad7,
        KeyCode::Numpad8,
        KeyCode::Numpad9,
        KeyCode::Numpad0,
    ];
    const HIGH_FUNCTION: [KeyCode; 12] =
        [F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24];
    let run = |keys: &[KeyCode], first: u32| {
        keys.iter()
            .position(|&key| key == code)
            .map(|index| first + index as u32)
    };
    if let Some(usage) = run(&LETTERS, 0x04)
        .or_else(|| run(&DIGITS, 0x1E))
        .or_else(|| run(&FUNCTION, 0x3A))
        .or_else(|| run(&PAD_DIGITS, 0x59))
        .or_else(|| run(&HIGH_FUNCTION, 0x68))
    {
        return Some(usage);
    }
    Some(match code {
        KeyCode::Enter => 0x28,
        KeyCode::Escape => 0x29,
        KeyCode::Backspace => 0x2A,
        KeyCode::Tab => 0x2B,
        KeyCode::Space => 0x2C,
        KeyCode::Minus => 0x2D,
        KeyCode::Equal => 0x2E,
        KeyCode::BracketLeft => 0x2F,
        KeyCode::BracketRight => 0x30,
        KeyCode::Backslash => 0x31,
        KeyCode::Semicolon => 0x33,
        KeyCode::Quote => 0x34,
        KeyCode::Backquote => 0x35,
        KeyCode::Comma => 0x36,
        KeyCode::Period => 0x37,
        KeyCode::Slash => 0x38,
        KeyCode::CapsLock => 0x39,
        KeyCode::PrintScreen => 0x46,
        KeyCode::ScrollLock => 0x47,
        KeyCode::Pause => 0x48,
        KeyCode::Insert => 0x49,
        KeyCode::Home => 0x4A,
        KeyCode::PageUp => 0x4B,
        KeyCode::Delete => 0x4C,
        KeyCode::End => 0x4D,
        KeyCode::PageDown => 0x4E,
        KeyCode::ArrowRight => 0x4F,
        KeyCode::ArrowLeft => 0x50,
        KeyCode::ArrowDown => 0x51,
        KeyCode::ArrowUp => 0x52,
        KeyCode::NumLock => 0x53,
        KeyCode::NumpadDivide => 0x54,
        KeyCode::NumpadMultiply => 0x55,
        KeyCode::NumpadSubtract => 0x56,
        KeyCode::NumpadAdd => 0x57,
        KeyCode::NumpadEnter => 0x58,
        KeyCode::NumpadDecimal => 0x63,
        KeyCode::IntlBackslash => 0x64,
        KeyCode::ContextMenu => 0x65,
        KeyCode::NumpadEqual => 0x67,
        KeyCode::ControlLeft => 0xE0,
        KeyCode::ShiftLeft => 0xE1,
        KeyCode::AltLeft => 0xE2,
        KeyCode::SuperLeft => 0xE3,
        KeyCode::ControlRight => 0xE4,
        KeyCode::ShiftRight => 0xE5,
        KeyCode::AltRight => 0xE6,
        KeyCode::SuperRight => 0xE7,
        _ => return None,
    })
}

/// The `VELLUM_KEY_` code for a key, or `None` for a key the interface does not carry. It
/// carries every key the developer host's `key_code` maps, and a test holds the two tables equal.
/// F11 is carried by neither: `is_fullscreen_key` takes it first.
fn key_code(code: KeyCode) -> Option<u32> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let Some(index) = LETTERS.iter().position(|&letter| letter == code) {
        return Some(VELLUM_KEY_A + index as u32);
    }
    if let Some(index) = DIGITS.iter().position(|&digit| digit == code) {
        return Some(VELLUM_KEY_DIGIT0 + index as u32);
    }
    Some(match code {
        KeyCode::Enter | KeyCode::NumpadEnter => VELLUM_KEY_ENTER,
        KeyCode::Escape => VELLUM_KEY_ESCAPE,
        KeyCode::Space => VELLUM_KEY_SPACE,
        KeyCode::Tab => VELLUM_KEY_TAB,
        KeyCode::Backspace => VELLUM_KEY_BACKSPACE,
        KeyCode::Delete => VELLUM_KEY_DELETE,
        KeyCode::ArrowUp => VELLUM_KEY_ARROW_UP,
        KeyCode::ArrowDown => VELLUM_KEY_ARROW_DOWN,
        KeyCode::ArrowLeft => VELLUM_KEY_ARROW_LEFT,
        KeyCode::ArrowRight => VELLUM_KEY_ARROW_RIGHT,
        KeyCode::BrowserBack => VELLUM_KEY_BACK,
        KeyCode::Home => VELLUM_KEY_HOME,
        KeyCode::End => VELLUM_KEY_END,
        KeyCode::PageUp => VELLUM_KEY_PAGE_UP,
        KeyCode::PageDown => VELLUM_KEY_PAGE_DOWN,
        KeyCode::F1 => VELLUM_KEY_F1,
        KeyCode::F2 => VELLUM_KEY_F2,
        KeyCode::F3 => VELLUM_KEY_F3,
        KeyCode::F4 => VELLUM_KEY_F4,
        KeyCode::F5 => VELLUM_KEY_F5,
        KeyCode::F6 => VELLUM_KEY_F6,
        KeyCode::F7 => VELLUM_KEY_F7,
        KeyCode::F8 => VELLUM_KEY_F8,
        KeyCode::F9 => VELLUM_KEY_F9,
        KeyCode::F10 => VELLUM_KEY_F10,
        KeyCode::F12 => VELLUM_KEY_F12,
        KeyCode::Minus => VELLUM_KEY_MINUS,
        KeyCode::Equal => VELLUM_KEY_EQUAL,
        KeyCode::Comma => VELLUM_KEY_COMMA,
        KeyCode::Period => VELLUM_KEY_PERIOD,
        KeyCode::Slash => VELLUM_KEY_SLASH,
        KeyCode::BracketLeft => VELLUM_KEY_BRACKET_LEFT,
        KeyCode::BracketRight => VELLUM_KEY_BRACKET_RIGHT,
        KeyCode::Backslash => VELLUM_KEY_BACKSLASH,
        KeyCode::ControlLeft | KeyCode::ControlRight => VELLUM_KEY_CONTROL,
        _ => return None,
    })
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
