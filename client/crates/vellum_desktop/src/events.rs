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
    VELLUM_ALT, VELLUM_BUTTON_MIDDLE, VELLUM_BUTTON_NONE, VELLUM_BUTTON_PRIMARY,
    VELLUM_BUTTON_SECONDARY, VELLUM_COMMAND, VELLUM_CONTROL, VELLUM_KEY_A, VELLUM_KEY_ARROW_DOWN,
    VELLUM_KEY_ARROW_LEFT, VELLUM_KEY_ARROW_RIGHT, VELLUM_KEY_ARROW_UP, VELLUM_KEY_BACK,
    VELLUM_KEY_BACKSLASH, VELLUM_KEY_BACKSPACE, VELLUM_KEY_BRACKET_LEFT, VELLUM_KEY_BRACKET_RIGHT,
    VELLUM_KEY_COMMA, VELLUM_KEY_CONTROL, VELLUM_KEY_DELETE, VELLUM_KEY_DIGIT0, VELLUM_KEY_DOWN,
    VELLUM_KEY_END, VELLUM_KEY_ENTER, VELLUM_KEY_EQUAL, VELLUM_KEY_ESCAPE, VELLUM_KEY_F1,
    VELLUM_KEY_F2, VELLUM_KEY_F3, VELLUM_KEY_F4, VELLUM_KEY_F5, VELLUM_KEY_F6, VELLUM_KEY_F7,
    VELLUM_KEY_F8, VELLUM_KEY_F9, VELLUM_KEY_F10, VELLUM_KEY_F12, VELLUM_KEY_HOME,
    VELLUM_KEY_MINUS, VELLUM_KEY_PAGE_DOWN, VELLUM_KEY_PAGE_UP, VELLUM_KEY_PERIOD,
    VELLUM_KEY_REPEAT, VELLUM_KEY_SLASH, VELLUM_KEY_SPACE, VELLUM_KEY_TAB, VELLUM_KEY_UP,
    VELLUM_PHASE_CANCEL, VELLUM_PHASE_DOWN, VELLUM_PHASE_LEAVE, VELLUM_PHASE_MOVE, VELLUM_PHASE_UP,
    VELLUM_PHASE_WHEEL, VELLUM_POINTER_MOUSE, VELLUM_POINTER_TOUCH, VELLUM_SHIFT,
    VELLUM_WHEEL_LINES, VELLUM_WHEEL_PIXELS, VellumKey, VellumPointer,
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
    /// Typed or committed text, inserted at the caret (`vellum_client_text_insert`).
    Insert(String),
    /// The text an input method is composing; empty ends it (`vellum_client_text_preedit`).
    Preedit(String),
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
    /// The mouse buttons held, one bit each for the primary, secondary and middle button.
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
                    _ => return None,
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
        let phase = match (state, repeat) {
            (ElementState::Pressed, false) => VELLUM_KEY_DOWN,
            (ElementState::Pressed, true) => VELLUM_KEY_REPEAT,
            (ElementState::Released, _) => VELLUM_KEY_UP,
        };
        Some(Event::Key(VellumKey {
            code: key_code(code)?,
            phase,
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
