//! The C types of `include/vellum_client.h` and their conversions to and from the client's own. Every
//! enumerated value crosses as a `uint32_t` with named constants, and a value no constant
//! names is dropped rather than converted, so that no value from C can make an invalid Rust
//! enum.

use std::ffi::{CString, c_char, c_void};

use app_client::command::{Cursor, Haptic, Request};
use glam::Vec2;
use kit_ui::input::{
    Button, Insets, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind, PointerPhase,
};

/// The interface's major version: a host refuses a library whose major differs from its own.
/// Any change to the layout of `VellumRequest`, `VellumWake`, `VellumPointer` or `VellumKey`, or to
/// a function's arguments or result, or removing a function, raises it.
pub const VELLUM_INTERFACE_MAJOR: u32 = 2;
/// The interface's minor version: raised for each new function. A host looks up every function
/// added after minor 0 by name, so it works with a library of a higher minor.
pub const VELLUM_INTERFACE_MINOR: u32 = 7;

/// Returned by a function that did what it was asked.
pub const VELLUM_STATUS_OK: u32 = 0;
/// Returned by a function that could not do what it was asked, and by every call after a panic
/// in the library has failed the client.
pub const VELLUM_STATUS_FAILED: u32 = 1;

/// A phone's host: iOS or Android.
pub const VELLUM_MODE_MOBILE: u32 = 0;
/// A desktop host that loads the library: macOS, Windows or Linux.
pub const VELLUM_MODE_COMPUTER: u32 = 1;

/// For `vellum_client_surface_window` on macOS: `handle` is the `CAMetalLayer` of the host's
/// layer-backed view.
pub const VELLUM_WINDOW_APPKIT_VIEW: u32 = 0;
/// For `vellum_client_surface_window` on Windows: `handle` is the `HWND` and `handle2` the
/// `HINSTANCE`.
pub const VELLUM_WINDOW_WIN32: u32 = 1;
/// For `vellum_client_surface_window` on Linux under X11: `handle` is the X11 `Window` XID cast
/// to a pointer, and `handle2` the `Display *`, or NULL for the default display.
pub const VELLUM_WINDOW_XLIB: u32 = 2;
/// For `vellum_client_surface_window` on Linux under Wayland: `handle` is the `wl_surface *`
/// and `handle2` the `wl_display *`.
pub const VELLUM_WINDOW_WAYLAND: u32 = 3;

/// For `vellum_client_pointer_wheel`: the wheel's movement is in points.
pub const VELLUM_WHEEL_PIXELS: u32 = 0;
/// For `vellum_client_pointer_wheel`: the wheel's movement is in lines, which the library turns
/// into points with its own data.
pub const VELLUM_WHEEL_LINES: u32 = 1;

/// What `vellum_client_new` starts. `size` is the number of bytes of it the host filled in:
/// the library reads only those, and takes every field after them as zero, so that a field
/// added at the end does not break a host built before it.
#[repr(C)]
pub struct VellumConfig {
    /// `sizeof(VellumConfig)` as the host was built, or fewer bytes.
    pub size: u32,
    /// The recording to replay, a UTF-8 C string: `<data_dir>/<fixture>.json` is read. NULL
    /// plays a live game.
    pub fixture: *const c_char,
    /// The app's writable folder, a UTF-8 C string: recordings are read there, and frame logs,
    /// replays and the ledger of games written there. With `VELLUM_MODE_COMPUTER` it may be NULL,
    /// for the installed app's folders (`vellum_shell::Dirs::for_installed_app`), and the frame
    /// log is then written in the cache's frames folder, as the static binary's is.
    pub data_dir: *const c_char,
    /// In a debug build, the name of an agent (`vellum_search::AGENTS`) that answers the
    /// person's decisions in a fresh live game, for unattended runs. NULL for a person.
    /// Ignored in a release build.
    pub stand_in: *const c_char,
    /// In a debug build, the deck key for `stand_in` (`vellum_protocol::DECKS`). NULL for the
    /// default (`wu-control`). Ignored in a release build.
    pub stand_in_deck: *const c_char,
    /// In a debug build, the opponent agent for `stand_in`. NULL for the default
    /// (`options::OPPONENT`). Ignored in a release build.
    pub stand_in_opponent: *const c_char,
    /// In a debug build, the seed for `stand_in`'s game. 0 for the clock. Ignored in a release
    /// build.
    pub stand_in_seed: u64,
    /// The display's highest refresh rate, in frames a second.
    pub display_hz: f32,
    /// Called with `context` and `wake_generation`, from any thread, when an input arrives from
    /// another thread while the host may have paused its ticks: the host asks for a frame soon,
    /// hopping to its main thread itself. May be NULL.
    pub wake: Option<unsafe extern "C" fn(context: *mut c_void, generation: u64)>,
    pub context: *mut c_void,
    /// `VELLUM_MODE_MOBILE` or `VELLUM_MODE_COMPUTER`. A value no constant names fails the start.
    /// `VELLUM_MODE_COMPUTER` runs the whole desktop app, as `app::run` does for the static
    /// binary: it loads and saves the player's settings, measures the GPU before the first frame
    /// (the tier probe), plays audio at the saved levels and records its build's commit.
    pub mode: u32,
    /// The folder holding this version's files (the card store, audio and optional packs), a
    /// UTF-8 C string, or NULL for files built into the library.
    pub version_dir: *const c_char,
    /// The bytes the previous version of the library handed over (`vellum_client_handoff`), or
    /// NULL. `handoff_len` is their number.
    pub handoff: *const u8,
    pub handoff_len: u32,
    /// Passed back as the second argument of every call of `wake`, so that a host which has
    /// replaced the library can ignore a late wake from the one before.
    pub wake_generation: u64,
    /// The update channel the host follows (`"public"` or `"canary"`), a UTF-8 C string, or NULL
    /// for a build that was not installed by the updater.
    pub channel: *const c_char,
    /// Added in minor 6. The commit the host was built from, a UTF-8 C string, or NULL when its
    /// build did not record one.
    pub host_commit: *const c_char,
    /// Added in minor 6. The host's `VELLUM_INTERFACE_MAJOR << 16 | VELLUM_INTERFACE_MINOR`, or 0
    /// from a host of minor 5 or lower, which leaves it unset.
    pub host_interface: u32,
}

/// The parts of the surface that system bars or a notch cover, in points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VellumInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// When the next frame is wanted: `kind` is one of the `VELLUM_WAKE_` values, and `at` the
/// platform's monotonic time in nanoseconds for `VELLUM_WAKE_AT`. `hz` is the rate the host
/// should ask its display for from now on.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VellumWake {
    pub kind: u32,
    pub at: u64,
    pub hz: f32,
}

pub const VELLUM_WAKE_NOW: u32 = 0;
pub const VELLUM_WAKE_AT: u32 = 1;
pub const VELLUM_WAKE_NEVER: u32 = 2;

pub const VELLUM_SUSPENDED: u32 = 0;
pub const VELLUM_RESUMED: u32 = 1;
pub const VELLUM_LOW_MEMORY: u32 = 2;
pub const VELLUM_UNFOCUSED: u32 = 3;
pub const VELLUM_FOCUSED: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VellumWindowSettings {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VellumPadTuning {
    pub dead_zone: f32,
    pub hysteresis: f32,
    pub repeat_delay_ms: u64,
    pub repeat_interval_ms: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VellumPadEvent {
    pub kind: u32,
    pub control: u32,
    pub stick: u32,
    pub phase: u32,
    pub points: f32,
}

pub const VELLUM_PAD_CONNECTED: u32 = 0;
pub const VELLUM_PAD_DISCONNECTED: u32 = 1;
pub const VELLUM_PAD_BUTTON_DOWN: u32 = 2;
pub const VELLUM_PAD_BUTTON_UP: u32 = 3;
pub const VELLUM_PAD_DIRECTION: u32 = 4;
pub const VELLUM_PAD_SCROLL: u32 = 5;
pub const VELLUM_PAD_BUTTON_SOUTH: u32 = 0;
pub const VELLUM_PAD_BUTTON_EAST: u32 = 1;
pub const VELLUM_PAD_BUTTON_WEST: u32 = 2;
pub const VELLUM_PAD_BUTTON_NORTH: u32 = 3;
pub const VELLUM_PAD_BUTTON_LEFT_SHOULDER: u32 = 4;
pub const VELLUM_PAD_BUTTON_RIGHT_SHOULDER: u32 = 5;
pub const VELLUM_PAD_BUTTON_LEFT_TRIGGER: u32 = 6;
pub const VELLUM_PAD_BUTTON_RIGHT_TRIGGER: u32 = 7;
pub const VELLUM_PAD_BUTTON_START: u32 = 8;
pub const VELLUM_PAD_BUTTON_SELECT: u32 = 9;
pub const VELLUM_PAD_BUTTON_DPAD_UP: u32 = 10;
pub const VELLUM_PAD_BUTTON_DPAD_DOWN: u32 = 11;
pub const VELLUM_PAD_BUTTON_DPAD_LEFT: u32 = 12;
pub const VELLUM_PAD_BUTTON_DPAD_RIGHT: u32 = 13;
pub const VELLUM_PAD_BUTTON_LEFT_STICK: u32 = 14;
pub const VELLUM_PAD_BUTTON_RIGHT_STICK: u32 = 15;
pub const VELLUM_PAD_STICK_DPAD: u32 = 0;
pub const VELLUM_PAD_STICK_LEFT: u32 = 1;
pub const VELLUM_PAD_DIRECTION_UP: u32 = 0;
pub const VELLUM_PAD_DIRECTION_DOWN: u32 = 1;
pub const VELLUM_PAD_DIRECTION_LEFT: u32 = 2;
pub const VELLUM_PAD_DIRECTION_RIGHT: u32 = 3;
pub const VELLUM_PAD_PHASE_DOWN: u32 = 0;
pub const VELLUM_PAD_PHASE_REPEAT: u32 = 1;
pub const VELLUM_PAD_PHASE_UP: u32 = 2;

/// A mouse, touch or pen event. `kind`, `phase` and `button` are `VELLUM_POINTER_`,
/// `VELLUM_PHASE_` and `VELLUM_BUTTON_` values, `modifiers` a sum of the modifier bits, and the
/// position logical points from the surface's top left.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VellumPointer {
    pub id: u32,
    pub kind: u32,
    pub phase: u32,
    pub x: f32,
    pub y: f32,
    pub button: u32,
    pub wheel_x: f32,
    pub wheel_y: f32,
    pub modifiers: u32,
}

/// A key event: `code` is a `VELLUM_KEY_` value, `phase` a `VELLUM_KEY_DOWN`, `REPEAT` or `UP`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VellumKey {
    pub code: u32,
    pub phase: u32,
    pub modifiers: u32,
}

/// Added in minor 7: a physical key. `usage` is its USB HID usage on the keyboard page (0x07),
/// such as 0x04 for A or 0xE0 for left Control; `phase` and `modifiers` are as in [`VellumKey`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VellumKeyCode {
    pub usage: u32,
    pub phase: u32,
    pub modifiers: u32,
}

/// Something the client asks of the platform: `kind` is a `VELLUM_REQUEST_` value. `haptic` is
/// a `VELLUM_HAPTIC_` value for a haptic. The rectangle is the edited field's, in points.
/// `text` is the field's contents, the path to share, the URL, the text to copy or the commit
/// to swap to, else NULL.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VellumRequest {
    pub kind: u32,
    pub haptic: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: *const c_char,
}

pub const VELLUM_POINTER_MOUSE: u32 = 0;
pub const VELLUM_POINTER_TOUCH: u32 = 1;
pub const VELLUM_POINTER_PEN: u32 = 2;

pub const VELLUM_PHASE_DOWN: u32 = 0;
pub const VELLUM_PHASE_MOVE: u32 = 1;
pub const VELLUM_PHASE_UP: u32 = 2;
pub const VELLUM_PHASE_CANCEL: u32 = 3;
pub const VELLUM_PHASE_LEAVE: u32 = 4;
pub const VELLUM_PHASE_WHEEL: u32 = 5;
/// Added in minor 7: a trackpad pinch, with the change in scale in `wheel_x`, positive to
/// enlarge.
pub const VELLUM_PHASE_MAGNIFY: u32 = 6;
/// Added in minor 7: a trackpad rotation, with degrees in `wheel_x`, counterclockwise positive.
pub const VELLUM_PHASE_ROTATE: u32 = 7;

pub const VELLUM_BUTTON_PRIMARY: u32 = 0;
pub const VELLUM_BUTTON_SECONDARY: u32 = 1;
pub const VELLUM_BUTTON_MIDDLE: u32 = 2;
pub const VELLUM_BUTTON_NONE: u32 = 3;
/// Added in minor 7: the mouse's back and forward side buttons.
pub const VELLUM_BUTTON_BACK: u32 = 4;
pub const VELLUM_BUTTON_FORWARD: u32 = 5;

pub const VELLUM_SHIFT: u32 = 1;
pub const VELLUM_CONTROL: u32 = 2;
pub const VELLUM_ALT: u32 = 4;
pub const VELLUM_COMMAND: u32 = 8;

pub const VELLUM_KEY_DOWN: u32 = 0;
pub const VELLUM_KEY_REPEAT: u32 = 1;
pub const VELLUM_KEY_UP: u32 = 2;

pub const VELLUM_REQUEST_BEGIN_TEXT_ENTRY: u32 = 0;
pub const VELLUM_REQUEST_END_TEXT_ENTRY: u32 = 1;
pub const VELLUM_REQUEST_SHARE: u32 = 2;
pub const VELLUM_REQUEST_HAPTIC: u32 = 3;
pub const VELLUM_REQUEST_OPEN_URL: u32 = 4;
pub const VELLUM_REQUEST_QUIT: u32 = 6;
pub const VELLUM_REQUEST_COPY: u32 = 7;
pub const VELLUM_REQUEST_PASTE: u32 = 8;
pub const VELLUM_REQUEST_SWAP: u32 = 9;
pub const VELLUM_REQUEST_RELOAD: u32 = 10;
/// Added in minor 7, and sent only to a host whose `host_interface` is at least `2 << 16 | 7`:
/// set the pointer's shape to the `VELLUM_CURSOR_` value in `haptic`.
pub const VELLUM_REQUEST_SET_CURSOR: u32 = 11;
/// Added in minor 7: bounce the dock icon or flash the taskbar button once while the window is
/// not focused.
pub const VELLUM_REQUEST_ATTENTION: u32 = 12;
/// Added in minor 7: set the window's title to `text`.
pub const VELLUM_REQUEST_SET_TITLE: u32 = 13;

pub const VELLUM_HAPTIC_LIGHT: u32 = 0;
pub const VELLUM_HAPTIC_MEDIUM: u32 = 1;

/// Added in minor 7: the pointer shapes of `VELLUM_REQUEST_SET_CURSOR`.
pub const VELLUM_CURSOR_DEFAULT: u32 = 0;
/// A hand.
pub const VELLUM_CURSOR_POINTER: u32 = 1;
pub const VELLUM_CURSOR_TEXT: u32 = 2;
pub const VELLUM_CURSOR_GRAB: u32 = 3;
pub const VELLUM_CURSOR_GRABBING: u32 = 4;
pub const VELLUM_CURSOR_NOT_ALLOWED: u32 = 5;
pub const VELLUM_CURSOR_HIDDEN: u32 = 6;

/// Every key code in the order of the header's `VELLUM_KEY_` values, which are its indexes:
/// `VELLUM_KEY_A` is 0 and `VELLUM_KEY_CONTROL` the last. Codes after `VELLUM_KEY_BACK` were
/// added in minor 5, and no code is ever renumbered.
pub const KEY_CODES: [KeyCode; 71] = {
    use KeyCode::{
        A, ArrowDown, ArrowLeft, ArrowRight, ArrowUp, B, Back, Backspace, C, D, Delete, Digit0,
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, E, Enter, Escape,
        F, G, H, I, J, K, L, M, N, O, P, Q, R, S, Space, T, Tab, U, V, W, X, Y, Z,
    };
    use KeyCode::{
        Backslash, BracketLeft, BracketRight, Comma, Control, End, Equal, F1, F2, F3, F4, F5, F6,
        F7, F8, F9, F10, F12, Home, Minus, PageDown, PageUp, Period, Slash,
    };
    [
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
        Back,
        Home,
        End,
        PageUp,
        PageDown,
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
        F12,
        Minus,
        Equal,
        Comma,
        Period,
        Slash,
        BracketLeft,
        BracketRight,
        Backslash,
        Control,
    ]
};

/// The modifier keys the bits of `bits` name, or `None` when a bit names none.
fn modifiers(bits: u32) -> Option<Modifiers> {
    if bits & !(VELLUM_SHIFT | VELLUM_CONTROL | VELLUM_ALT | VELLUM_COMMAND) != 0 {
        return None;
    }
    Some(Modifiers {
        shift: bits & VELLUM_SHIFT != 0,
        control: bits & VELLUM_CONTROL != 0,
        alt: bits & VELLUM_ALT != 0,
        command: bits & VELLUM_COMMAND != 0,
    })
}

/// The scale and safe area of a surface the host passed, as the client takes them. A scale
/// that is not a positive number becomes 1, since dividing the surface's pixels by it would
/// give a size in points that is infinite, negative or not a number. An inset that is not a
/// number or is negative becomes 0, since it would push the layout off the surface.
#[must_use]
pub fn surface_from_c(scale: f32, safe: VellumInsets) -> (f32, Insets) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let inset = |value: f32| {
        if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        }
    };
    let insets = Insets {
        top: inset(safe.top),
        right: inset(safe.right),
        bottom: inset(safe.bottom),
        left: inset(safe.left),
    };
    (scale, insets)
}

/// The client's pointer event for `event`, or `None` when its id is over 255, a value names
/// nothing, or its position or wheel is not a finite number (which no hit test can place).
#[must_use]
pub fn pointer_from_c(event: VellumPointer) -> Option<Pointer> {
    if ![event.x, event.y, event.wheel_x, event.wheel_y]
        .iter()
        .all(|value| value.is_finite())
    {
        return None;
    }
    let kind = match event.kind {
        VELLUM_POINTER_MOUSE => PointerKind::Mouse,
        VELLUM_POINTER_TOUCH => PointerKind::Touch,
        VELLUM_POINTER_PEN => PointerKind::Pen,
        _ => return None,
    };
    let phase = match event.phase {
        VELLUM_PHASE_DOWN => PointerPhase::Down,
        VELLUM_PHASE_MOVE => PointerPhase::Move,
        VELLUM_PHASE_UP => PointerPhase::Up,
        VELLUM_PHASE_CANCEL => PointerPhase::Cancel,
        VELLUM_PHASE_LEAVE => PointerPhase::Leave,
        VELLUM_PHASE_WHEEL => PointerPhase::Wheel,
        _ => return None,
    };
    let button = match event.button {
        VELLUM_BUTTON_PRIMARY => Button::Primary,
        VELLUM_BUTTON_SECONDARY => Button::Secondary,
        VELLUM_BUTTON_MIDDLE => Button::Middle,
        VELLUM_BUTTON_NONE => Button::None,
        _ => return None,
    };
    Some(Pointer {
        id: u8::try_from(event.id).ok()?,
        kind,
        phase,
        position: Vec2::new(event.x, event.y),
        button,
        wheel: Vec2::new(event.wheel_x, event.wheel_y),
        modifiers: modifiers(event.modifiers)?,
    })
}

/// The client's key event for `event`, or `None` when a value names nothing.
#[must_use]
pub fn key_from_c(event: VellumKey) -> Option<Key> {
    Some(Key {
        code: *KEY_CODES.get(usize::try_from(event.code).ok()?)?,
        phase: key_phase(event.phase)?,
        modifiers: modifiers(event.modifiers)?,
    })
}

/// The client's key event for a physical key (`vellum_client_key_code`), or `None` when its
/// usage is not a key Vellum carries or its phase or modifier bits name nothing.
#[must_use]
pub fn key_from_code(event: VellumKeyCode) -> Option<Key> {
    Some(Key {
        code: KeyCode::from_hid(event.usage)?,
        phase: key_phase(event.phase)?,
        modifiers: modifiers(event.modifiers)?,
    })
}

fn key_phase(phase: u32) -> Option<KeyPhase> {
    match phase {
        VELLUM_KEY_DOWN => Some(KeyPhase::Down),
        VELLUM_KEY_REPEAT => Some(KeyPhase::Repeat),
        VELLUM_KEY_UP => Some(KeyPhase::Up),
        _ => None,
    }
}

/// `request` as the header's struct, with its text put in `text`, which the struct points
/// into. `None` for a request the platform does not carry out (saving settings, music and
/// sound levels), which the app will handle itself.
pub fn request_to_c(request: &Request, text: &mut CString) -> Option<VellumRequest> {
    let mut out = VellumRequest {
        kind: 0,
        haptic: 0,
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
        text: std::ptr::null(),
    };
    let mut set_text = |contents: &str| {
        // A NUL cannot cross in a C string, so one in the text is left out.
        *text = CString::new(contents.replace('\0', "")).unwrap_or_default();
        text.as_ptr()
    };
    match request {
        Request::BeginTextEntry { rect, text, .. } => {
            out.kind = VELLUM_REQUEST_BEGIN_TEXT_ENTRY;
            out.x = rect.x;
            out.y = rect.y;
            out.width = rect.width;
            out.height = rect.height;
            out.text = set_text(text);
        }
        Request::EndTextEntry => out.kind = VELLUM_REQUEST_END_TEXT_ENTRY,
        Request::Share { path } => {
            out.kind = VELLUM_REQUEST_SHARE;
            out.text = set_text(&path.to_string_lossy());
        }
        Request::Haptic(haptic) => {
            out.kind = VELLUM_REQUEST_HAPTIC;
            out.haptic = match haptic {
                Haptic::Light => VELLUM_HAPTIC_LIGHT,
                Haptic::Medium => VELLUM_HAPTIC_MEDIUM,
            };
        }
        Request::OpenUrl(url) => {
            out.kind = VELLUM_REQUEST_OPEN_URL;
            out.text = set_text(url);
        }
        // A phone's text is edited in its native field, which copies and pastes for itself, and
        // a phone's app is never quit or swapped, so a phone host never sees these five. A
        // desktop host that loads the library carries each out.
        Request::Quit => out.kind = VELLUM_REQUEST_QUIT,
        Request::Copy(copied) => {
            out.kind = VELLUM_REQUEST_COPY;
            out.text = set_text(copied);
        }
        Request::Paste => out.kind = VELLUM_REQUEST_PASTE,
        Request::SwapLibrary(commit) => {
            out.kind = VELLUM_REQUEST_SWAP;
            out.text = set_text(commit);
        }
        Request::Reload => out.kind = VELLUM_REQUEST_RELOAD,
        Request::SetCursor(cursor) => {
            out.kind = VELLUM_REQUEST_SET_CURSOR;
            out.haptic = match cursor {
                Cursor::Default => VELLUM_CURSOR_DEFAULT,
                Cursor::Text => VELLUM_CURSOR_TEXT,
            };
        }
        Request::Attention => out.kind = VELLUM_REQUEST_ATTENTION,
        // The app's feed takes the bug report's picture and saves the report, as it sees each
        // request first; nothing exports bug reports from a phone yet.
        Request::SaveSettings(_)
        | Request::ExportBugs
        | Request::FreezeFrame
        | Request::SaveBug { .. }
        | Request::Music(_)
        | Request::Audio { .. }
        // The app has no testing screen outside a tools build, which replays in the app itself.
        | Request::Replay { .. } => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;
    use std::path::PathBuf;

    use app_client::settings::Settings;
    use kit_frame::frame::ElementId;
    use kit_ui::input::Rect;

    use super::*;

    /// `request` as the header's struct, and its text as Rust's.
    fn convert(request: &Request) -> Option<(VellumRequest, Option<String>)> {
        let mut text = CString::default();
        let out = request_to_c(request, &mut text)?;
        let read = (!out.text.is_null()).then(|| {
            // SAFETY: a non-null `text` points into `text`, which is alive here.
            #[allow(unsafe_code)]
            let read = unsafe { CStr::from_ptr(out.text) };
            read.to_string_lossy().into_owned()
        });
        Some((out, read))
    }

    #[test]
    fn each_request_crosses_with_its_kind_rectangle_and_text() {
        let (begin, text) = convert(&Request::BeginTextEntry {
            field: ElementId(7),
            rect: Rect {
                x: 1.0,
                y: 2.0,
                width: 30.0,
                height: 4.0,
            },
            text: "héllo".to_owned(),
        })
        .expect("crosses");
        assert_eq!(
            (begin.kind, begin.x, begin.y, begin.width, begin.height),
            (VELLUM_REQUEST_BEGIN_TEXT_ENTRY, 1.0, 2.0, 30.0, 4.0)
        );
        assert_eq!(text.as_deref(), Some("héllo"));

        let (end, text) = convert(&Request::EndTextEntry).expect("crosses");
        assert_eq!((end.kind, text), (VELLUM_REQUEST_END_TEXT_ENTRY, None));

        let (share, text) = convert(&Request::Share {
            path: PathBuf::from("/tmp/game.json"),
        })
        .expect("crosses");
        assert_eq!(share.kind, VELLUM_REQUEST_SHARE);
        assert_eq!(text.as_deref(), Some("/tmp/game.json"));

        for (haptic, value) in [
            (Haptic::Light, VELLUM_HAPTIC_LIGHT),
            (Haptic::Medium, VELLUM_HAPTIC_MEDIUM),
        ] {
            let (out, text) = convert(&Request::Haptic(haptic)).expect("crosses");
            assert_eq!(
                (out.kind, out.haptic, text),
                (VELLUM_REQUEST_HAPTIC, value, None)
            );
        }

        let (url, text) =
            convert(&Request::OpenUrl("https://example.com/a\0b".to_owned())).expect("crosses");
        assert_eq!(url.kind, VELLUM_REQUEST_OPEN_URL);
        assert_eq!(text.as_deref(), Some("https://example.com/ab"));

        for (request, kind, expected) in [
            (Request::Quit, VELLUM_REQUEST_QUIT, None),
            (
                Request::Copy("copied".to_owned()),
                VELLUM_REQUEST_COPY,
                Some("copied"),
            ),
            (Request::Paste, VELLUM_REQUEST_PASTE, None),
            (
                Request::SwapLibrary("abc123".to_owned()),
                VELLUM_REQUEST_SWAP,
                Some("abc123"),
            ),
            (Request::Reload, VELLUM_REQUEST_RELOAD, None),
        ] {
            let (out, text) = convert(&request).expect("crosses");
            assert_eq!((out.kind, text.as_deref()), (kind, expected), "{request:?}");
        }
    }

    #[test]
    fn requests_the_app_keeps_do_not_cross() {
        for request in [
            Request::SaveSettings(Settings::default()),
            Request::Music(None),
            Request::Audio {
                master: 100,
                music: 50,
                effects: 50,
                muted: false,
            },
        ] {
            assert!(convert(&request).is_none(), "{request:?} crossed");
        }
    }

    #[test]
    fn values_no_constant_names_are_dropped() {
        let touch = VellumPointer {
            id: 1,
            kind: VELLUM_POINTER_TOUCH,
            button: VELLUM_BUTTON_PRIMARY,
            modifiers: VELLUM_SHIFT | VELLUM_COMMAND,
            ..VellumPointer::default()
        };
        let pointer = pointer_from_c(touch).expect("a touch converts");
        assert_eq!(pointer.kind, PointerKind::Touch);
        assert!(pointer.modifiers.shift && pointer.modifiers.command);
        assert!(!pointer.modifiers.control && !pointer.modifiers.alt);
        assert!(pointer_from_c(VellumPointer { id: 256, ..touch }).is_none());
        assert!(pointer_from_c(VellumPointer { kind: 99, ..touch }).is_none());
        assert!(pointer_from_c(VellumPointer { phase: 6, ..touch }).is_none());
        assert!(pointer_from_c(VellumPointer { button: 4, ..touch }).is_none());
        assert!(
            pointer_from_c(VellumPointer {
                x: f32::NAN,
                ..touch
            })
            .is_none()
        );
        assert!(
            pointer_from_c(VellumPointer {
                wheel_y: f32::INFINITY,
                ..touch
            })
            .is_none()
        );
        assert!(
            pointer_from_c(VellumPointer {
                modifiers: 16,
                ..touch
            })
            .is_none()
        );

        let back = VellumKey {
            code: 46,
            phase: VELLUM_KEY_UP,
            modifiers: 0,
        };
        assert_eq!(key_from_c(back).map(|key| key.code), Some(KeyCode::Back));
        assert_eq!(
            key_from_c(VellumKey { code: 0, ..back }).map(|key| key.code),
            Some(KeyCode::A)
        );
        assert_eq!(
            key_from_c(VellumKey { code: 70, ..back }).map(|key| key.code),
            Some(KeyCode::Control)
        );
        assert!(key_from_c(VellumKey { code: 71, ..back }).is_none());
        assert!(key_from_c(VellumKey { phase: 3, ..back }).is_none());

        // A physical key arrives by its USB HID usage: semicolon (0x33) and keypad 1 (0x59) are
        // different keys, and neither is the key a `VellumKey` code names.
        let usage = |usage, phase| VellumKeyCode {
            usage,
            phase,
            modifiers: 0,
        };
        let semicolon = key_from_code(usage(0x33, VELLUM_KEY_DOWN)).expect("semicolon is a key");
        let keypad_one = key_from_code(usage(0x59, VELLUM_KEY_DOWN)).expect("keypad 1 is a key");
        assert_eq!(semicolon.code, KeyCode::Semicolon);
        assert_eq!(keypad_one.code, KeyCode::Numpad1);
        assert_ne!(semicolon.code, keypad_one.code);
        assert_eq!(
            key_from_code(usage(0xE5, VELLUM_KEY_UP)).map(|key| (key.code, key.phase)),
            Some((KeyCode::Shift, KeyPhase::Up))
        );
        assert!(
            key_from_code(usage(0x32, VELLUM_KEY_DOWN)).is_none(),
            "non-US # is not carried"
        );
        assert!(key_from_code(usage(0x33, 3)).is_none());
    }

    #[test]
    #[allow(clippy::float_cmp)] // The replacements are exact values, not computed ones.
    fn a_surface_scale_or_inset_that_is_not_a_size_is_replaced() {
        let safe = VellumInsets {
            top: 47.0,
            right: -3.0,
            bottom: f32::NAN,
            left: f32::INFINITY,
        };
        let (scale, insets) = surface_from_c(3.0, safe);
        assert_eq!(scale, 3.0);
        assert_eq!(
            (insets.top, insets.right, insets.bottom, insets.left),
            (47.0, 0.0, 0.0, 0.0)
        );
        for bad in [0.0, -2.0, f32::NAN, f32::INFINITY] {
            assert_eq!(surface_from_c(bad, safe).0, 1.0, "scale {bad}");
        }
    }
}
