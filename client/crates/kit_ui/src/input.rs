//! Pointer, keyboard, and asset data used by the client and its controls.

use glam::Vec2;

pub use kit_base::atlas::{AssetReady, FaceId, FaceSize, GlyphCell, GlyphKey, IconCell, Tier};
pub use kit_base::geometry::{Insets, Rect, Size, Window};

/// A mouse, touch or pen event. It carries no time: what it starts begins at the `now` of the
/// next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// 0 for the mouse, then one for each finger.
    pub id: u8,
    pub kind: PointerKind,
    pub phase: PointerPhase,
    /// Logical points from the window's top left corner.
    pub position: Vec2,
    pub button: Button,
    /// Logical points scrolled, for `PointerPhase::Wheel`.
    pub wheel: Vec2,
    pub modifiers: Modifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Mouse,
    Touch,
    Pen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
    /// The pointer left the window.
    Leave,
    Wheel,
    /// A trackpad pinch: `Pointer::wheel.x` is the change in scale, positive to enlarge.
    Magnify,
    /// A trackpad rotation: `Pointer::wheel.x` is degrees, counterclockwise positive.
    Rotate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
    /// A mouse's back button.
    Back,
    /// A mouse's forward button.
    Forward,
    None,
}

/// The modifier keys held during an event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per modifier key, as the platforms report them"
)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub command: bool,
}

/// A key event. It carries no time, like a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub phase: KeyPhase,
    pub modifiers: Modifiers,
}

/// Closed: the keys Vellum binds, and `Back` for Android's back button. A host drops a key that
/// is not here. A host that reports physical keys sends a USB HID usage instead, which
/// [`KeyCode::from_hid`] maps to one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCode {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Enter,
    Escape,
    Space,
    Tab,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    /// The function keys F1 to F12, which the manual table binds (F11 and F12 change a life
    /// total, for one).
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    /// The punctuation keys the manual table binds, by the physical key, as the web's
    /// `KeyboardEvent.code` names them.
    Minus,
    Equal,
    Comma,
    Period,
    Slash,
    BracketLeft,
    BracketRight,
    Backslash,
    /// Either Control key on its own, which the full-control hold binds as MTG Arena does. Its
    /// own press never counts as the Control modifier of the chord it makes
    /// (`element::Chord::of`), so that the press matches a binding of `Control` alone.
    Control,
    /// Either Shift, Alt (Option on the Mac) or Command (the Windows key elsewhere) key on its
    /// own, so that a binding can name a modifier key as its key, as `Control` does. As with
    /// `Control`, its own press never counts as that modifier of its chord.
    Shift,
    Alt,
    Command,
    /// `;`, `'` and `` ` `` and Insert, which a player can bind though the manual table does not.
    Semicolon,
    Quote,
    Backquote,
    Insert,
    /// The keypad's digits and operators, which are different keys from the row of digits.
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    Back,
}

impl KeyCode {
    /// The key for a USB HID usage on the keyboard page (0x07), or `None` for a usage Vellum
    /// does not carry. The keypad's Enter is Enter, and the left and right Control, Shift, Alt
    /// and Command keys are one key each. `Back` has no usage on this page.
    #[must_use]
    pub fn from_hid(usage: u32) -> Option<Self> {
        use KeyCode::{
            A, B, C, D, E, F, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, G, H, I, J, K, L,
            M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
        };
        const LETTERS: [KeyCode; 26] = [
            A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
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
        let at = |first: u32, keys: &[KeyCode]| {
            keys.get(usize::try_from(usage.checked_sub(first)?).ok()?)
                .copied()
        };
        if let Some(key) = at(0x04, &LETTERS)
            .or_else(|| at(0x1E, &DIGITS))
            .or_else(|| at(0x3A, &FUNCTION))
            .or_else(|| at(0x59, &PAD_DIGITS))
        {
            return Some(key);
        }
        Some(match usage {
            0x28 | 0x58 => Self::Enter,
            0x29 => Self::Escape,
            0x2A => Self::Backspace,
            0x2B => Self::Tab,
            0x2C => Self::Space,
            0x2D => Self::Minus,
            0x2E => Self::Equal,
            0x2F => Self::BracketLeft,
            0x30 => Self::BracketRight,
            0x31 => Self::Backslash,
            0x33 => Self::Semicolon,
            0x34 => Self::Quote,
            0x35 => Self::Backquote,
            0x36 => Self::Comma,
            0x37 => Self::Period,
            0x38 => Self::Slash,
            0x49 => Self::Insert,
            0x4A => Self::Home,
            0x4B => Self::PageUp,
            0x4C => Self::Delete,
            0x4D => Self::End,
            0x4E => Self::PageDown,
            0x4F => Self::ArrowRight,
            0x50 => Self::ArrowLeft,
            0x51 => Self::ArrowDown,
            0x52 => Self::ArrowUp,
            0x54 => Self::NumpadDivide,
            0x55 => Self::NumpadMultiply,
            0x56 => Self::NumpadSubtract,
            0x57 => Self::NumpadAdd,
            0x63 => Self::NumpadDecimal,
            0xE0 | 0xE4 => Self::Control,
            0xE1 | 0xE5 => Self::Shift,
            0xE2 | 0xE6 => Self::Alt,
            0xE3 | 0xE7 => Self::Command,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    Down,
    Repeat,
    Up,
}

/// A navigation action: what a key or a controller button means once the client's bindings have
/// mapped it, or what a test gives directly. It carries no time, like a key event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavEvent {
    pub action: Nav,
    pub phase: NavPhase,
}

/// Closed: the navigation actions, which move and use the one keyboard and controller focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Moves focus to the nearest target in that direction.
    Up,
    Down,
    Left,
    Right,
    /// Presses the focused target.
    Confirm,
    /// Closes what is open, or hides the focus.
    Cancel,
    /// Shows or hides the enlarged card for the focused target.
    Inspect,
    /// Presses the main action button, whatever is focused.
    Primary,
    /// Moves focus to the next group of targets, or the previous one.
    NextGroup,
    PreviousGroup,
    /// Moves focus to the numbered group, counting from 1.
    Group(u8),
    /// Scrolls the scroll area that holds the focus.
    ScrollUp,
    ScrollDown,
}

/// Whether a navigation action's key or button went down, repeats while held, or came up. The
/// host repeats a held one on its own timer, since the client reads no clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavPhase {
    Down,
    Repeat,
    Up,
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
pub enum PadButton {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Start,
    Select,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    /// Pressing a stick in.
    LeftStick,
    RightStick,
}

impl PadButton {
    /// Every button, in the order `kit_base::data::input::BUTTONS` lists their names.
    pub const ALL: [Self; 16] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::Start,
        Self::Select,
        Self::DPadUp,
        Self::DPadDown,
        Self::DPadLeft,
        Self::DPadRight,
        Self::LeftStick,
        Self::RightStick,
    ];

    /// The name a binding gives the button, by its position: `south`, `left_shoulder` and so on.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::South => "south",
            Self::East => "east",
            Self::West => "west",
            Self::North => "north",
            Self::LeftShoulder => "left_shoulder",
            Self::RightShoulder => "right_shoulder",
            Self::LeftTrigger => "left_trigger",
            Self::RightTrigger => "right_trigger",
            Self::Start => "start",
            Self::Select => "select",
            Self::DPadUp => "dpad_up",
            Self::DPadDown => "dpad_down",
            Self::DPadLeft => "dpad_left",
            Self::DPadRight => "dpad_right",
            Self::LeftStick => "left_stick",
            Self::RightStick => "right_stick",
        }
    }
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
pub enum PadStick {
    DPad,
    LeftStick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadDirection {
    Up,
    Down,
    Left,
    Right,
}

/// A change to the focused text field's text from outside the client's own key handling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextChange {
    /// The field's whole new text, sent by a phone host's native field on every change.
    Replace(String),
    /// Characters typed, or committed by an input method (winit's `Ime::Commit`), inserted at
    /// the caret in place of the selection.
    Insert(String),
    /// The text an input method is composing (winit's `Ime::Preedit`), shown underlined at the
    /// caret and not yet part of the field's text. An empty string ends the composing.
    Preedit(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Suspended,
    Resumed,
    LowMemory,
    /// The window gained (`true`) or lost (`false`) focus. Only the desktop host sends it:
    /// a phone's app is suspended instead.
    Focused(bool),
}

/// An event from the window, input devices or graphics host.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The drawing surface's size in logical points, how many physical pixels make one point,
    /// and the part of it that system bars and rounded corners leave clear.
    Surface {
        size: Size,
        scale: f32,
        safe_area: Insets,
    },
    /// A mouse, touch or pen event.
    Pointer(Pointer),
    Key(Key),
    /// A file dropped on the window, by its path and the pointer's position in logical points.
    /// The client takes no use for it yet.
    FileDropped {
        path: String,
        position: Vec2,
    },
    /// A navigation action, from a key or controller button mapped by the bindings or from a
    /// test.
    Nav(NavEvent),
    /// A game controller event. Only the desktop host reads controllers.
    Pad(PadEvent),
    /// Text typed into the focused field, or its native field's new contents on a phone.
    Text(TextChange),
    /// The platform's clipboard held this text when the client asked for it
    /// (`Request::Paste`): it is inserted at the focused field's caret.
    Paste(String),
    /// A face, or an atlas page of glyphs or icons, is ready on the GPU.
    Assets(AssetReady),
    /// The app was suspended or resumed, or the system is low on memory.
    Lifecycle(Lifecycle),
    /// Which platform the host runs on, sent once at startup: whether `Cmd` in a shortcut
    /// means the Command key, as on the Mac, or Control. Until it arrives the client takes the
    /// Mac's.
    Platform {
        mac: bool,
    },
    /// The desktop host's window went to full screen (`true`) or to a window (`false`) by a
    /// key, not by the settings sheet: the client changes the Full Screen setting to follow.
    Fullscreen(bool),
    /// The player resized the desktop window by hand and stopped: its inner size in logical
    /// points. The client saves it as the windowed size.
    WindowSize {
        width: u32,
        height: u32,
    },
    /// The visual tier to draw in.
    Tier(Tier),
    /// Whether the operating system's accessibility settings prefer reduced motion. Hosts send
    /// it at startup and whenever the system setting changes. Until it arrives the client takes
    /// full motion. It decides reduced motion only while the Reduce Motion setting is System.
    ReduceMotion(bool),
    /// The operating system's preferred language as a BCP 47 language tag (such as `"fr-CA"`
    /// or `"ja"`). Hosts send it at startup. When the player has no saved Locale, the client
    /// uses the matching language if it is one of the six, else English.
    Language(String),
}
