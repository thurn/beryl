//! The C types of `include/beryl_client.h` and their conversions to and from the client's own. Every
//! enumerated value crosses as a `uint32_t` with named constants, and a value no constant
//! names is dropped rather than converted, so that no value from C can make an invalid Rust
//! enum.

use std::ffi::{CString, c_char, c_void};

use app_client::command::{Haptic, Request};
use glam::Vec2;
use kit_ui::input::{
    Button, Insets, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind, PointerPhase,
};

/// The interface's major version: a host refuses a library whose major differs from its own.
/// Any change to the layout of `BerylRequest`, `BerylWake`, `BerylPointer` or `BerylKey`, or to
/// a function's arguments or result, or removing a function, raises it.
pub const BERYL_INTERFACE_MAJOR: u32 = 2;
/// The interface's minor version: raised for each new function. A host looks up every function
/// added after minor 0 by name, so it works with a library of a higher minor.
pub const BERYL_INTERFACE_MINOR: u32 = 4;

/// Returned by a function that did what it was asked.
pub const BERYL_STATUS_OK: u32 = 0;
/// Returned by a function that could not do what it was asked, and by every call after a panic
/// in the library has failed the client.
pub const BERYL_STATUS_FAILED: u32 = 1;

/// A phone's host: iOS or Android.
pub const BERYL_MODE_MOBILE: u32 = 0;
/// A desktop host that loads the library: macOS, Windows or Linux.
pub const BERYL_MODE_COMPUTER: u32 = 1;

/// For `beryl_client_surface_window` on macOS: `handle` is the `CAMetalLayer` of the host's
/// layer-backed view.
pub const BERYL_WINDOW_APPKIT_VIEW: u32 = 0;
/// For `beryl_client_surface_window` on Windows: `handle` is the `HWND` and `handle2` the
/// `HINSTANCE`.
pub const BERYL_WINDOW_WIN32: u32 = 1;
/// For `beryl_client_surface_window` on Linux under X11: `handle` is the X11 `Window` XID cast
/// to a pointer, and `handle2` the `Display *`, or NULL for the default display.
pub const BERYL_WINDOW_XLIB: u32 = 2;
/// For `beryl_client_surface_window` on Linux under Wayland: `handle` is the `wl_surface *`
/// and `handle2` the `wl_display *`.
pub const BERYL_WINDOW_WAYLAND: u32 = 3;

/// For `beryl_client_pointer_wheel`: the wheel's movement is in points.
pub const BERYL_WHEEL_PIXELS: u32 = 0;
/// For `beryl_client_pointer_wheel`: the wheel's movement is in lines, which the library turns
/// into points with its own data.
pub const BERYL_WHEEL_LINES: u32 = 1;

/// What `beryl_client_new` starts. `size` is the number of bytes of it the host filled in:
/// the library reads only those, and takes every field after them as zero, so that a field
/// added at the end does not break a host built before it.
#[repr(C)]
pub struct BerylConfig {
    /// `sizeof(BerylConfig)` as the host was built, or fewer bytes.
    pub size: u32,
    /// The recording to replay, a UTF-8 C string: `<data_dir>/<fixture>.json` is read. NULL
    /// plays a live game.
    pub fixture: *const c_char,
    /// The app's writable folder, a UTF-8 C string: recordings are read there, and frame logs,
    /// replays and the ledger of games written there. With `BERYL_MODE_COMPUTER` it may be NULL,
    /// for the installed app's folders (`beryl_shell::Dirs::for_installed_app`), and the frame
    /// log is then written in the cache's frames folder, as the static binary's is.
    pub data_dir: *const c_char,
    /// In a debug build, the name of an agent (`beryl_search::AGENTS`) that answers the
    /// person's decisions in a fresh live game, for unattended runs. NULL for a person.
    /// Ignored in a release build.
    pub stand_in: *const c_char,
    /// In a debug build, the deck key for `stand_in` (`beryl_protocol::DECKS`). NULL for the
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
    /// `BERYL_MODE_MOBILE` or `BERYL_MODE_COMPUTER`. A value no constant names fails the start.
    /// `BERYL_MODE_COMPUTER` runs the whole desktop app, as `app::run` does for the static
    /// binary: it loads and saves the player's settings, measures the GPU before the first frame
    /// (the tier probe), plays audio at the saved levels and records its build's commit.
    pub mode: u32,
    /// The folder holding this version's files (the card store, audio and optional packs), a
    /// UTF-8 C string, or NULL for files built into the library.
    pub version_dir: *const c_char,
    /// The bytes the previous version of the library handed over (`beryl_client_handoff`), or
    /// NULL. `handoff_len` is their number.
    pub handoff: *const u8,
    pub handoff_len: u32,
    /// Passed back as the second argument of every call of `wake`, so that a host which has
    /// replaced the library can ignore a late wake from the one before.
    pub wake_generation: u64,
    /// The update channel the host follows (`"public"` or `"canary"`), a UTF-8 C string, or NULL
    /// for a build that was not installed by the updater.
    pub channel: *const c_char,
}

/// The parts of the surface that system bars or a notch cover, in points.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BerylInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// When the next frame is wanted: `kind` is one of the `BERYL_WAKE_` values, and `at` the
/// platform's monotonic time in nanoseconds for `BERYL_WAKE_AT`. `hz` is the rate the host
/// should ask its display for from now on.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerylWake {
    pub kind: u32,
    pub at: u64,
    pub hz: f32,
}

pub const BERYL_WAKE_NOW: u32 = 0;
pub const BERYL_WAKE_AT: u32 = 1;
pub const BERYL_WAKE_NEVER: u32 = 2;

pub const BERYL_SUSPENDED: u32 = 0;
pub const BERYL_RESUMED: u32 = 1;
pub const BERYL_LOW_MEMORY: u32 = 2;
pub const BERYL_UNFOCUSED: u32 = 3;
pub const BERYL_FOCUSED: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BerylWindowSettings {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BerylPadTuning {
    pub dead_zone: f32,
    pub hysteresis: f32,
    pub repeat_delay_ms: u64,
    pub repeat_interval_ms: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BerylPadEvent {
    pub kind: u32,
    pub control: u32,
    pub stick: u32,
    pub phase: u32,
    pub points: f32,
}

pub const BERYL_PAD_CONNECTED: u32 = 0;
pub const BERYL_PAD_DISCONNECTED: u32 = 1;
pub const BERYL_PAD_BUTTON_DOWN: u32 = 2;
pub const BERYL_PAD_BUTTON_UP: u32 = 3;
pub const BERYL_PAD_DIRECTION: u32 = 4;
pub const BERYL_PAD_SCROLL: u32 = 5;
pub const BERYL_PAD_BUTTON_SOUTH: u32 = 0;
pub const BERYL_PAD_BUTTON_EAST: u32 = 1;
pub const BERYL_PAD_BUTTON_WEST: u32 = 2;
pub const BERYL_PAD_BUTTON_NORTH: u32 = 3;
pub const BERYL_PAD_BUTTON_LEFT_SHOULDER: u32 = 4;
pub const BERYL_PAD_BUTTON_RIGHT_SHOULDER: u32 = 5;
pub const BERYL_PAD_BUTTON_LEFT_TRIGGER: u32 = 6;
pub const BERYL_PAD_BUTTON_RIGHT_TRIGGER: u32 = 7;
pub const BERYL_PAD_BUTTON_START: u32 = 8;
pub const BERYL_PAD_BUTTON_SELECT: u32 = 9;
pub const BERYL_PAD_BUTTON_DPAD_UP: u32 = 10;
pub const BERYL_PAD_BUTTON_DPAD_DOWN: u32 = 11;
pub const BERYL_PAD_BUTTON_DPAD_LEFT: u32 = 12;
pub const BERYL_PAD_BUTTON_DPAD_RIGHT: u32 = 13;
pub const BERYL_PAD_BUTTON_LEFT_STICK: u32 = 14;
pub const BERYL_PAD_BUTTON_RIGHT_STICK: u32 = 15;
pub const BERYL_PAD_STICK_DPAD: u32 = 0;
pub const BERYL_PAD_STICK_LEFT: u32 = 1;
pub const BERYL_PAD_DIRECTION_UP: u32 = 0;
pub const BERYL_PAD_DIRECTION_DOWN: u32 = 1;
pub const BERYL_PAD_DIRECTION_LEFT: u32 = 2;
pub const BERYL_PAD_DIRECTION_RIGHT: u32 = 3;
pub const BERYL_PAD_PHASE_DOWN: u32 = 0;
pub const BERYL_PAD_PHASE_REPEAT: u32 = 1;
pub const BERYL_PAD_PHASE_UP: u32 = 2;

/// A mouse, touch or pen event. `kind`, `phase` and `button` are `BERYL_POINTER_`,
/// `BERYL_PHASE_` and `BERYL_BUTTON_` values, `modifiers` a sum of the modifier bits, and the
/// position logical points from the surface's top left.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BerylPointer {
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

/// A key event: `code` is a `BERYL_KEY_` value, `phase` a `BERYL_KEY_DOWN`, `REPEAT` or `UP`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BerylKey {
    pub code: u32,
    pub phase: u32,
    pub modifiers: u32,
}

/// Something the client asks of the platform: `kind` is a `BERYL_REQUEST_` value. `haptic` is
/// a `BERYL_HAPTIC_` value for a haptic. The rectangle is the edited field's, in points.
/// `text` is the field's contents, the path to share, the URL, the text to copy or the commit
/// to swap to, else NULL.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerylRequest {
    pub kind: u32,
    pub haptic: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: *const c_char,
}

pub const BERYL_POINTER_MOUSE: u32 = 0;
pub const BERYL_POINTER_TOUCH: u32 = 1;
pub const BERYL_POINTER_PEN: u32 = 2;

pub const BERYL_PHASE_DOWN: u32 = 0;
pub const BERYL_PHASE_MOVE: u32 = 1;
pub const BERYL_PHASE_UP: u32 = 2;
pub const BERYL_PHASE_CANCEL: u32 = 3;
pub const BERYL_PHASE_LEAVE: u32 = 4;
pub const BERYL_PHASE_WHEEL: u32 = 5;

pub const BERYL_BUTTON_PRIMARY: u32 = 0;
pub const BERYL_BUTTON_SECONDARY: u32 = 1;
pub const BERYL_BUTTON_MIDDLE: u32 = 2;
pub const BERYL_BUTTON_NONE: u32 = 3;

pub const BERYL_SHIFT: u32 = 1;
pub const BERYL_CONTROL: u32 = 2;
pub const BERYL_ALT: u32 = 4;
pub const BERYL_COMMAND: u32 = 8;

pub const BERYL_KEY_DOWN: u32 = 0;
pub const BERYL_KEY_REPEAT: u32 = 1;
pub const BERYL_KEY_UP: u32 = 2;

pub const BERYL_REQUEST_BEGIN_TEXT_ENTRY: u32 = 0;
pub const BERYL_REQUEST_END_TEXT_ENTRY: u32 = 1;
pub const BERYL_REQUEST_SHARE: u32 = 2;
pub const BERYL_REQUEST_HAPTIC: u32 = 3;
pub const BERYL_REQUEST_OPEN_URL: u32 = 4;
pub const BERYL_REQUEST_QUIT: u32 = 6;
pub const BERYL_REQUEST_COPY: u32 = 7;
pub const BERYL_REQUEST_PASTE: u32 = 8;
pub const BERYL_REQUEST_SWAP: u32 = 9;
pub const BERYL_REQUEST_RELOAD: u32 = 10;

pub const BERYL_HAPTIC_LIGHT: u32 = 0;
pub const BERYL_HAPTIC_MEDIUM: u32 = 1;

/// Every key code in the order of the header's `BERYL_KEY_` values, which are its indexes:
/// `BERYL_KEY_A` is 0 and `BERYL_KEY_BACK` the last.
pub const KEY_CODES: [KeyCode; 47] = {
    use KeyCode::{
        A, ArrowDown, ArrowLeft, ArrowRight, ArrowUp, B, Back, Backspace, C, D, Delete, Digit0,
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, E, Enter, Escape,
        F, G, H, I, J, K, L, M, N, O, P, Q, R, S, Space, T, Tab, U, V, W, X, Y, Z,
    };
    [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z, Digit0,
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Enter, Escape,
        Space, Tab, Backspace, Delete, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Back,
    ]
};

/// The modifier keys the bits of `bits` name, or `None` when a bit names none.
fn modifiers(bits: u32) -> Option<Modifiers> {
    if bits & !(BERYL_SHIFT | BERYL_CONTROL | BERYL_ALT | BERYL_COMMAND) != 0 {
        return None;
    }
    Some(Modifiers {
        shift: bits & BERYL_SHIFT != 0,
        control: bits & BERYL_CONTROL != 0,
        alt: bits & BERYL_ALT != 0,
        command: bits & BERYL_COMMAND != 0,
    })
}

/// The scale and safe area of a surface the host passed, as the client takes them. A scale
/// that is not a positive number becomes 1, since dividing the surface's pixels by it would
/// give a size in points that is infinite, negative or not a number. An inset that is not a
/// number or is negative becomes 0, since it would push the layout off the surface.
#[must_use]
pub fn surface_from_c(scale: f32, safe: BerylInsets) -> (f32, Insets) {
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
pub fn pointer_from_c(event: BerylPointer) -> Option<Pointer> {
    if ![event.x, event.y, event.wheel_x, event.wheel_y]
        .iter()
        .all(|value| value.is_finite())
    {
        return None;
    }
    let kind = match event.kind {
        BERYL_POINTER_MOUSE => PointerKind::Mouse,
        BERYL_POINTER_TOUCH => PointerKind::Touch,
        BERYL_POINTER_PEN => PointerKind::Pen,
        _ => return None,
    };
    let phase = match event.phase {
        BERYL_PHASE_DOWN => PointerPhase::Down,
        BERYL_PHASE_MOVE => PointerPhase::Move,
        BERYL_PHASE_UP => PointerPhase::Up,
        BERYL_PHASE_CANCEL => PointerPhase::Cancel,
        BERYL_PHASE_LEAVE => PointerPhase::Leave,
        BERYL_PHASE_WHEEL => PointerPhase::Wheel,
        _ => return None,
    };
    let button = match event.button {
        BERYL_BUTTON_PRIMARY => Button::Primary,
        BERYL_BUTTON_SECONDARY => Button::Secondary,
        BERYL_BUTTON_MIDDLE => Button::Middle,
        BERYL_BUTTON_NONE => Button::None,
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
pub fn key_from_c(event: BerylKey) -> Option<Key> {
    let phase = match event.phase {
        BERYL_KEY_DOWN => KeyPhase::Down,
        BERYL_KEY_REPEAT => KeyPhase::Repeat,
        BERYL_KEY_UP => KeyPhase::Up,
        _ => return None,
    };
    Some(Key {
        code: *KEY_CODES.get(usize::try_from(event.code).ok()?)?,
        phase,
        modifiers: modifiers(event.modifiers)?,
    })
}

/// `request` as the header's struct, with its text put in `text`, which the struct points
/// into. `None` for a request the platform does not carry out (saving settings, music and
/// sound levels), which the app will handle itself.
pub fn request_to_c(request: &Request, text: &mut CString) -> Option<BerylRequest> {
    let mut out = BerylRequest {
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
            out.kind = BERYL_REQUEST_BEGIN_TEXT_ENTRY;
            out.x = rect.x;
            out.y = rect.y;
            out.width = rect.width;
            out.height = rect.height;
            out.text = set_text(text);
        }
        Request::EndTextEntry => out.kind = BERYL_REQUEST_END_TEXT_ENTRY,
        Request::Share { path } => {
            out.kind = BERYL_REQUEST_SHARE;
            out.text = set_text(&path.to_string_lossy());
        }
        Request::Haptic(haptic) => {
            out.kind = BERYL_REQUEST_HAPTIC;
            out.haptic = match haptic {
                Haptic::Light => BERYL_HAPTIC_LIGHT,
                Haptic::Medium => BERYL_HAPTIC_MEDIUM,
            };
        }
        Request::OpenUrl(url) => {
            out.kind = BERYL_REQUEST_OPEN_URL;
            out.text = set_text(url);
        }
        // A phone's text is edited in its native field, which copies and pastes for itself, and
        // a phone's app is never quit or swapped, so a phone host never sees these five. A
        // desktop host that loads the library carries each out.
        Request::Quit => out.kind = BERYL_REQUEST_QUIT,
        Request::Copy(copied) => {
            out.kind = BERYL_REQUEST_COPY;
            out.text = set_text(copied);
        }
        Request::Paste => out.kind = BERYL_REQUEST_PASTE,
        Request::SwapLibrary(commit) => {
            out.kind = BERYL_REQUEST_SWAP;
            out.text = set_text(commit);
        }
        Request::Reload => out.kind = BERYL_REQUEST_RELOAD,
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
    fn convert(request: &Request) -> Option<(BerylRequest, Option<String>)> {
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
            (BERYL_REQUEST_BEGIN_TEXT_ENTRY, 1.0, 2.0, 30.0, 4.0)
        );
        assert_eq!(text.as_deref(), Some("héllo"));

        let (end, text) = convert(&Request::EndTextEntry).expect("crosses");
        assert_eq!((end.kind, text), (BERYL_REQUEST_END_TEXT_ENTRY, None));

        let (share, text) = convert(&Request::Share {
            path: PathBuf::from("/tmp/game.json"),
        })
        .expect("crosses");
        assert_eq!(share.kind, BERYL_REQUEST_SHARE);
        assert_eq!(text.as_deref(), Some("/tmp/game.json"));

        for (haptic, value) in [
            (Haptic::Light, BERYL_HAPTIC_LIGHT),
            (Haptic::Medium, BERYL_HAPTIC_MEDIUM),
        ] {
            let (out, text) = convert(&Request::Haptic(haptic)).expect("crosses");
            assert_eq!(
                (out.kind, out.haptic, text),
                (BERYL_REQUEST_HAPTIC, value, None)
            );
        }

        let (url, text) =
            convert(&Request::OpenUrl("https://example.com/a\0b".to_owned())).expect("crosses");
        assert_eq!(url.kind, BERYL_REQUEST_OPEN_URL);
        assert_eq!(text.as_deref(), Some("https://example.com/ab"));

        for (request, kind, expected) in [
            (Request::Quit, BERYL_REQUEST_QUIT, None),
            (
                Request::Copy("copied".to_owned()),
                BERYL_REQUEST_COPY,
                Some("copied"),
            ),
            (Request::Paste, BERYL_REQUEST_PASTE, None),
            (
                Request::SwapLibrary("abc123".to_owned()),
                BERYL_REQUEST_SWAP,
                Some("abc123"),
            ),
            (Request::Reload, BERYL_REQUEST_RELOAD, None),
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
        let touch = BerylPointer {
            id: 1,
            kind: BERYL_POINTER_TOUCH,
            button: BERYL_BUTTON_PRIMARY,
            modifiers: BERYL_SHIFT | BERYL_COMMAND,
            ..BerylPointer::default()
        };
        let pointer = pointer_from_c(touch).expect("a touch converts");
        assert_eq!(pointer.kind, PointerKind::Touch);
        assert!(pointer.modifiers.shift && pointer.modifiers.command);
        assert!(!pointer.modifiers.control && !pointer.modifiers.alt);
        assert!(pointer_from_c(BerylPointer { id: 256, ..touch }).is_none());
        assert!(pointer_from_c(BerylPointer { kind: 99, ..touch }).is_none());
        assert!(pointer_from_c(BerylPointer { phase: 6, ..touch }).is_none());
        assert!(pointer_from_c(BerylPointer { button: 4, ..touch }).is_none());
        assert!(
            pointer_from_c(BerylPointer {
                x: f32::NAN,
                ..touch
            })
            .is_none()
        );
        assert!(
            pointer_from_c(BerylPointer {
                wheel_y: f32::INFINITY,
                ..touch
            })
            .is_none()
        );
        assert!(
            pointer_from_c(BerylPointer {
                modifiers: 16,
                ..touch
            })
            .is_none()
        );

        let back = BerylKey {
            code: 46,
            phase: BERYL_KEY_UP,
            modifiers: 0,
        };
        assert_eq!(key_from_c(back).map(|key| key.code), Some(KeyCode::Back));
        assert_eq!(
            key_from_c(BerylKey { code: 0, ..back }).map(|key| key.code),
            Some(KeyCode::A)
        );
        assert!(key_from_c(BerylKey { code: 47, ..back }).is_none());
        assert!(key_from_c(BerylKey { phase: 3, ..back }).is_none());
    }

    #[test]
    #[allow(clippy::float_cmp)] // The replacements are exact values, not computed ones.
    fn a_surface_scale_or_inset_that_is_not_a_size_is_replaced() {
        let safe = BerylInsets {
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
