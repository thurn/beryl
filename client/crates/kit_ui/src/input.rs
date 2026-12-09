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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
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
/// is not here.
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
    Back,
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
