//! The library's C interface as this host was built against it: the types and functions that
//! `client/crates/vellum_client/include/vellum_client.h` declares, written again here because the
//! host links no other Vellum crate. A test reads the header and compares each function's name
//! and number of arguments with [`Api`]'s table, and each struct's size with the header's fields.
//!
//! [`Api::load`] opens a library, checks its interface version, resolves every function by
//! name, and checks that the library reports the commit its verified manifest names. The library is never unloaded: closing a client stops its threads, and the mapping
//! stays until the process ends.
#![expect(
    unsafe_code,
    reason = "the C interface: loading a library and calling its functions"
)]

use std::ffi::{c_char, c_void};

use crate::client::library_commit;
use crate::library::ValidatedLibrary;
use crate::swap::same_commit;

/// The interface major this host speaks. A library with another major is refused.
pub const INTERFACE_MAJOR: u32 = 2;

/// The interface minor this host was built against, which it reports to the library in
/// `VellumConfig.host_interface` so that a later library knows what this host can do.
pub const INTERFACE_MINOR: u32 = 7;

pub const VELLUM_STATUS_FAILED: u32 = 1;

pub const VELLUM_MODE_COMPUTER: u32 = 1;

#[cfg(test)]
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

pub const VELLUM_POINTER_MOUSE: u32 = 0;
pub const VELLUM_POINTER_TOUCH: u32 = 1;

pub const VELLUM_PHASE_DOWN: u32 = 0;
pub const VELLUM_PHASE_MOVE: u32 = 1;
pub const VELLUM_PHASE_UP: u32 = 2;
pub const VELLUM_PHASE_CANCEL: u32 = 3;
pub const VELLUM_PHASE_LEAVE: u32 = 4;
pub const VELLUM_PHASE_WHEEL: u32 = 5;
/// Added in minor 7: a trackpad pinch, with the change in scale in `wheel_x`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not send it yet")
)]
pub const VELLUM_PHASE_MAGNIFY: u32 = 6;
/// Added in minor 7: a trackpad rotation, with counterclockwise degrees in `wheel_x`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not send it yet")
)]
pub const VELLUM_PHASE_ROTATE: u32 = 7;

pub const VELLUM_BUTTON_PRIMARY: u32 = 0;
pub const VELLUM_BUTTON_SECONDARY: u32 = 1;
pub const VELLUM_BUTTON_MIDDLE: u32 = 2;
pub const VELLUM_BUTTON_NONE: u32 = 3;
/// Added in minor 7: the mouse's side buttons.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not send it yet")
)]
pub const VELLUM_BUTTON_BACK: u32 = 4;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not send it yet")
)]
pub const VELLUM_BUTTON_FORWARD: u32 = 5;

pub const VELLUM_SHIFT: u32 = 1;
pub const VELLUM_CONTROL: u32 = 2;
pub const VELLUM_ALT: u32 = 4;
pub const VELLUM_COMMAND: u32 = 8;

pub const VELLUM_KEY_A: u32 = 0;
pub const VELLUM_KEY_DIGIT0: u32 = 26;
pub const VELLUM_KEY_ENTER: u32 = 36;
pub const VELLUM_KEY_ESCAPE: u32 = 37;
pub const VELLUM_KEY_SPACE: u32 = 38;
pub const VELLUM_KEY_TAB: u32 = 39;
pub const VELLUM_KEY_BACKSPACE: u32 = 40;
pub const VELLUM_KEY_DELETE: u32 = 41;
pub const VELLUM_KEY_ARROW_UP: u32 = 42;
pub const VELLUM_KEY_ARROW_DOWN: u32 = 43;
pub const VELLUM_KEY_ARROW_LEFT: u32 = 44;
pub const VELLUM_KEY_ARROW_RIGHT: u32 = 45;
pub const VELLUM_KEY_BACK: u32 = 46;
pub const VELLUM_KEY_HOME: u32 = 47;
pub const VELLUM_KEY_END: u32 = 48;
pub const VELLUM_KEY_PAGE_UP: u32 = 49;
pub const VELLUM_KEY_PAGE_DOWN: u32 = 50;
pub const VELLUM_KEY_F1: u32 = 51;
pub const VELLUM_KEY_F2: u32 = 52;
pub const VELLUM_KEY_F3: u32 = 53;
pub const VELLUM_KEY_F4: u32 = 54;
pub const VELLUM_KEY_F5: u32 = 55;
pub const VELLUM_KEY_F6: u32 = 56;
pub const VELLUM_KEY_F7: u32 = 57;
pub const VELLUM_KEY_F8: u32 = 58;
pub const VELLUM_KEY_F9: u32 = 59;
pub const VELLUM_KEY_F10: u32 = 60;
pub const VELLUM_KEY_F12: u32 = 61;
pub const VELLUM_KEY_MINUS: u32 = 62;
pub const VELLUM_KEY_EQUAL: u32 = 63;
pub const VELLUM_KEY_COMMA: u32 = 64;
pub const VELLUM_KEY_PERIOD: u32 = 65;
pub const VELLUM_KEY_SLASH: u32 = 66;
pub const VELLUM_KEY_BRACKET_LEFT: u32 = 67;
pub const VELLUM_KEY_BRACKET_RIGHT: u32 = 68;
pub const VELLUM_KEY_BACKSLASH: u32 = 69;
pub const VELLUM_KEY_CONTROL: u32 = 70;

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
/// Added in minor 7.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_REQUEST_SET_CURSOR: u32 = 11;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_REQUEST_ATTENTION: u32 = 12;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_REQUEST_SET_TITLE: u32 = 13;

/// Added in minor 7: the pointer shapes `VELLUM_REQUEST_SET_CURSOR` carries in `haptic`.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_DEFAULT: u32 = 0;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_POINTER: u32 = 1;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_TEXT: u32 = 2;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_GRAB: u32 = 3;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_GRABBING: u32 = 4;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_NOT_ALLOWED: u32 = 5;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "minor 7: the host does not carry it out yet")
)]
pub const VELLUM_CURSOR_HIDDEN: u32 = 6;

#[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "macOS only"))]
pub const VELLUM_WINDOW_APPKIT_VIEW: u32 = 0;
#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "Windows only")
)]
pub const VELLUM_WINDOW_WIN32: u32 = 1;
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "Linux only")
)]
pub const VELLUM_WINDOW_XLIB: u32 = 2;
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "Linux only")
)]
pub const VELLUM_WINDOW_WAYLAND: u32 = 3;

pub const VELLUM_WHEEL_PIXELS: u32 = 0;
pub const VELLUM_WHEEL_LINES: u32 = 1;

/// The library's client, which only the library reads.
#[repr(C)]
pub struct VellumClient {
    _opaque: [u8; 0],
}

/// The wake callback: called with the context and the generation it was given.
pub type WakeFn = unsafe extern "C" fn(context: *mut c_void, generation: u64);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VellumConfig {
    pub size: u32,
    pub fixture: *const c_char,
    pub data_dir: *const c_char,
    pub stand_in: *const c_char,
    pub stand_in_deck: *const c_char,
    pub stand_in_opponent: *const c_char,
    pub stand_in_seed: u64,
    pub display_hz: f32,
    pub wake: Option<WakeFn>,
    pub context: *mut c_void,
    pub mode: u32,
    pub version_dir: *const c_char,
    pub handoff: *const u8,
    pub handoff_len: u32,
    pub wake_generation: u64,
    pub channel: *const c_char,
    pub host_commit: *const c_char,
    pub host_interface: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VellumInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VellumWake {
    pub kind: u32,
    pub at: u64,
    pub hz: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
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

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VellumKey {
    pub code: u32,
    pub phase: u32,
    pub modifiers: u32,
}

/// Added in minor 7: a physical key as a USB HID usage on the keyboard page (0x07), with
/// `phase` and `modifiers` as in [`VellumKey`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VellumKeyCode {
    pub usage: u32,
    pub phase: u32,
    pub modifiers: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VellumRequest {
    pub kind: u32,
    pub haptic: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: *const c_char,
}

impl Default for VellumRequest {
    fn default() -> Self {
        Self {
            kind: 0,
            haptic: 0,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            text: std::ptr::null(),
        }
    }
}

/// The number of arguments in a list of argument types.
#[cfg(test)]
macro_rules! count {
    () => { 0 };
    ($head:ty $(, $rest:ty)*) => { 1 + count!($($rest),*) };
}

/// Declares [`Api`], one field for each function of the header, with the code that resolves
/// them by name and the list of names and argument counts that the header test compares.
/// Written as a macro because each function's name appears as a field, a symbol and a list
/// entry, which no `const fn` can derive from one another.
macro_rules! api {
    (
        required { $($name:ident($($arg:ty),*) $(-> $ret:ty)?;)* }
        optional { $($opt:ident($($opt_arg:ty),*) $(-> $opt_ret:ty)?;)* }
    ) => {
        /// The library's functions. Those of minor 0 are required; each added after it is an
        /// `Option`, absent from an older library.
        #[derive(Clone, Copy)]
        #[expect(
            dead_code,
            reason = "every function is resolved, so a library missing one is refused at load"
        )]
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            $(pub $opt: Option<unsafe extern "C" fn($($opt_arg),*) $(-> $opt_ret)?>,)*
        }

        impl Api {
            /// Each function's name and number of arguments, in the order of the header.
            #[cfg(test)]
            pub const SIGNATURES: &[(&str, usize)] = &[
                $((stringify!($name), count!($($arg),*)),)*
                $((stringify!($opt), count!($($opt_arg),*)),)*
            ];

            /// Resolves every function in `library` by name.
            ///
            /// # Safety
            ///
            /// `library` exports these names with the header's signatures.
            unsafe fn resolve(library: &libloading::Library) -> Result<Api, String> {
                Ok(Api {
                    $($name: {
                        // SAFETY: the caller's promise that the symbol has this signature.
                        let symbol = unsafe {
                            library.get::<unsafe extern "C" fn($($arg),*) $(-> $ret)?>(
                                concat!(stringify!($name), "\0").as_bytes(),
                            )
                        };
                        *symbol.map_err(|error| {
                            format!("the library has no {}: {error}", stringify!($name))
                        })?
                    },)*
                    $($opt: {
                        // SAFETY: as above.
                        let symbol = unsafe {
                            library.get::<unsafe extern "C" fn($($opt_arg),*) $(-> $opt_ret)?>(
                                concat!(stringify!($opt), "\0").as_bytes(),
                            )
                        };
                        symbol.ok().map(|symbol| *symbol)
                    },)*
                })
            }
        }
    };
}

api! {
    required {
        vellum_interface_version() -> u32;
        vellum_build_info() -> *const c_char;
        vellum_threads_running() -> u32;
        vellum_client_new(*const VellumConfig) -> *mut VellumClient;
        vellum_client_status(*mut VellumClient) -> u32;
        vellum_client_surface(*mut VellumClient, *mut c_void, u32, u32, f32, VellumInsets) -> u32;
        vellum_client_surface_window(
            *mut VellumClient, u32, *mut c_void, *mut c_void, u32, u32, f32, VellumInsets
        ) -> u32;
        vellum_client_offscreen(*mut VellumClient, u32, u32) -> u32;
        vellum_client_surface_lost(*mut VellumClient) -> u32;
        vellum_client_pointer(*mut VellumClient, VellumPointer);
        vellum_client_pointer_wheel(*mut VellumClient, VellumPointer, u32) -> u32;
        vellum_client_key(*mut VellumClient, VellumKey);
        vellum_client_text(*mut VellumClient, *const c_char) -> u32;
        vellum_client_text_insert(*mut VellumClient, *const c_char) -> u32;
        vellum_client_text_preedit(*mut VellumClient, *const c_char) -> u32;
        vellum_client_paste(*mut VellumClient, *const c_char) -> u32;
        vellum_client_lifecycle(*mut VellumClient, u32) -> u32;
        vellum_client_frame(*mut VellumClient, u64) -> VellumWake;
        vellum_client_next_request(*mut VellumClient, *mut VellumRequest) -> bool;
        vellum_client_handoff(*mut VellumClient, *mut c_char, u32) -> u32;
        vellum_client_close(*mut VellumClient);
    }
    optional {
        vellum_client_reduce_motion(*mut VellumClient, bool) -> u32;
        vellum_client_language(*mut VellumClient, *const c_char) -> u32;
        vellum_client_new_with_language(*const VellumConfig, *const c_char) -> *mut VellumClient;
        vellum_client_start_error() -> *const c_char;
        vellum_client_window_settings(*mut VellumClient, *mut VellumWindowSettings) -> u32;
        vellum_client_fullscreen(*mut VellumClient, bool) -> u32;
        vellum_client_window_size(*mut VellumClient, u32, u32) -> u32;
        vellum_client_display_hz(*mut VellumClient, f32) -> u32;
        vellum_client_pad_tuning(*mut VellumClient, *mut VellumPadTuning) -> u32;
        vellum_client_pad(*mut VellumClient, VellumPadEvent) -> u32;
        vellum_crash_monitor(*const c_char) -> u32;
        vellum_client_frame_window(*mut VellumClient, u64, bool) -> VellumWake;
        vellum_client_frames_shown(*mut VellumClient) -> u64;
        vellum_client_key_code(*mut VellumClient, VellumKeyCode) -> u32;
        vellum_client_file_dropped(*mut VellumClient, *const c_char, f32, f32) -> u32;
    }
}

impl Api {
    /// Opens the validated library, checks that its interface major is [`INTERFACE_MAJOR`],
    /// resolves its functions, and refuses it when its `vellum_build_info` names a commit other
    /// than the one its verified manifest names. The library stays loaded until the process ends.
    ///
    /// The commit check catches a packaging error that put one build's library in another
    /// version's folder or seed: the signature vouches for the manifest and the file hashes, but
    /// only the library itself can say which build it is. A library loaded by an explicit test
    /// path has no manifest, so it is not checked.
    pub fn load(validated: &ValidatedLibrary) -> Result<Api, String> {
        let path = validated.library();
        // SAFETY: loading runs the library's initializers. `ValidatedLibrary` guarantees that a
        // downloaded version passed manifest signature, base-file integrity, and path-containment
        // checks, and that a packaged seed resolved inside its platform install anchor.
        let library = unsafe { libloading::Library::new(path) }
            .map_err(|error| format!("{} did not load: {error}", path.display()))?;
        // SAFETY: every version of the library exports `vellum_interface_version` taking nothing
        // and returning a `uint32_t`, so it can be called before anything else is trusted.
        let version = unsafe {
            let symbol = library
                .get::<unsafe extern "C" fn() -> u32>(b"vellum_interface_version\0")
                .map_err(|error| format!("{} has no interface version: {error}", path.display()))?;
            symbol()
        };
        check_version(version)?;
        // SAFETY: a library of this major exports these functions with these signatures.
        let api = unsafe { Api::resolve(&library) }?;
        // Never unloaded: a closed client's code may still be on a stack, and a swap loads the
        // next version from a different path.
        std::mem::forget(library);
        if let Some(expected) = validated.commit() {
            let reported = library_commit(&api).unwrap_or_default();
            if !same_commit(&reported, expected) {
                return Err(format!(
                    "{} was built from {reported:?}, and its manifest names {expected}",
                    path.display()
                ));
            }
        }
        Ok(api)
    }
}

/// Refuses an interface `version` whose major is not this host's. A higher minor only adds
/// functions, which are looked up as optional.
pub fn check_version(version: u32) -> Result<(), String> {
    let (major, minor) = (version >> 16, version & 0xffff);
    if major == INTERFACE_MAJOR {
        Ok(())
    } else {
        Err(format!(
            "the library's interface is {major}.{minor}, and this host speaks {INTERFACE_MAJOR}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = include_str!("../../vellum_client/include/vellum_client.h");

    /// Each function the header declares, as its name and number of arguments, in order.
    fn header_functions() -> Vec<(String, usize)> {
        let mut found = Vec::new();
        // Join the header's lines with comments removed, then split it into declarations.
        let mut text = String::new();
        let mut rest = HEADER;
        while let Some(start) = rest.find("/*") {
            text.push_str(&rest[..start]);
            let end = rest[start..].find("*/").expect("every comment ends") + start + 2;
            rest = &rest[end..];
        }
        text.push_str(rest);
        let text: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join(" ");
        for declaration in text.split([';', '{', '}']) {
            let declaration = declaration.trim();
            let Some(open) = declaration.find('(') else {
                continue;
            };
            let before = &declaration[..open];
            let name = before
                .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default();
            if !name.starts_with("vellum_") || declaration.contains("(*") {
                continue;
            }
            let close = declaration.rfind(')').expect("arguments close");
            let arguments = declaration[open + 1..close].trim();
            let count = if arguments == "void" {
                0
            } else {
                arguments.split(',').count()
            };
            found.push((name.to_owned(), count));
        }
        found
    }

    #[test]
    fn every_function_of_the_header_is_declared_with_its_arguments() {
        let header = header_functions();
        assert!(
            header.len() > 10,
            "the header's functions are found: {header:?}"
        );
        let declared: Vec<(String, usize)> = Api::SIGNATURES
            .iter()
            .map(|&(name, count)| (name.to_owned(), count))
            .collect();
        assert_eq!(declared, header);
    }

    #[test]
    fn the_interface_major_is_the_headers() {
        let define = |name: &str| -> u32 {
            let line = HEADER
                .lines()
                .find(|line| line.starts_with(&format!("#define {name} ")))
                .expect("the define is there");
            line.rsplit(' ').next().unwrap().parse().unwrap()
        };
        assert_eq!(define("VELLUM_INTERFACE_MAJOR"), INTERFACE_MAJOR);
        assert_eq!(
            define("VELLUM_INTERFACE_MINOR"),
            INTERFACE_MINOR,
            "add the new functions as optional"
        );
    }

    #[test]
    fn the_constants_are_the_headers() {
        let constant = |name: &str| -> u32 {
            let line = HEADER
                .lines()
                .find(|line| line.trim_start().starts_with(&format!("{name} = ")))
                .unwrap_or_else(|| panic!("{name} is in the header"));
            line.split('=')
                .nth(1)
                .unwrap()
                .trim()
                .trim_end_matches(',')
                .parse()
                .unwrap()
        };
        let ours = [
            ("VELLUM_STATUS_FAILED", VELLUM_STATUS_FAILED),
            ("VELLUM_MODE_COMPUTER", VELLUM_MODE_COMPUTER),
            ("VELLUM_WAKE_NEVER", VELLUM_WAKE_NEVER),
            ("VELLUM_LOW_MEMORY", VELLUM_LOW_MEMORY),
            ("VELLUM_UNFOCUSED", VELLUM_UNFOCUSED),
            ("VELLUM_FOCUSED", VELLUM_FOCUSED),
            ("VELLUM_PAD_DIRECTION", VELLUM_PAD_DIRECTION),
            (
                "VELLUM_PAD_BUTTON_RIGHT_STICK",
                VELLUM_PAD_BUTTON_RIGHT_STICK,
            ),
            ("VELLUM_PAD_PHASE_REPEAT", VELLUM_PAD_PHASE_REPEAT),
            ("VELLUM_PHASE_WHEEL", VELLUM_PHASE_WHEEL),
            ("VELLUM_PHASE_MAGNIFY", VELLUM_PHASE_MAGNIFY),
            ("VELLUM_PHASE_ROTATE", VELLUM_PHASE_ROTATE),
            ("VELLUM_BUTTON_BACK", VELLUM_BUTTON_BACK),
            ("VELLUM_BUTTON_FORWARD", VELLUM_BUTTON_FORWARD),
            ("VELLUM_BUTTON_NONE", VELLUM_BUTTON_NONE),
            ("VELLUM_COMMAND", VELLUM_COMMAND),
            ("VELLUM_KEY_DIGIT0", VELLUM_KEY_DIGIT0),
            ("VELLUM_KEY_BACK", VELLUM_KEY_BACK),
            ("VELLUM_KEY_HOME", VELLUM_KEY_HOME),
            ("VELLUM_KEY_END", VELLUM_KEY_END),
            ("VELLUM_KEY_PAGE_UP", VELLUM_KEY_PAGE_UP),
            ("VELLUM_KEY_PAGE_DOWN", VELLUM_KEY_PAGE_DOWN),
            ("VELLUM_KEY_F1", VELLUM_KEY_F1),
            ("VELLUM_KEY_F2", VELLUM_KEY_F2),
            ("VELLUM_KEY_F3", VELLUM_KEY_F3),
            ("VELLUM_KEY_F4", VELLUM_KEY_F4),
            ("VELLUM_KEY_F5", VELLUM_KEY_F5),
            ("VELLUM_KEY_F6", VELLUM_KEY_F6),
            ("VELLUM_KEY_F7", VELLUM_KEY_F7),
            ("VELLUM_KEY_F8", VELLUM_KEY_F8),
            ("VELLUM_KEY_F9", VELLUM_KEY_F9),
            ("VELLUM_KEY_F10", VELLUM_KEY_F10),
            ("VELLUM_KEY_F12", VELLUM_KEY_F12),
            ("VELLUM_KEY_MINUS", VELLUM_KEY_MINUS),
            ("VELLUM_KEY_EQUAL", VELLUM_KEY_EQUAL),
            ("VELLUM_KEY_COMMA", VELLUM_KEY_COMMA),
            ("VELLUM_KEY_PERIOD", VELLUM_KEY_PERIOD),
            ("VELLUM_KEY_SLASH", VELLUM_KEY_SLASH),
            ("VELLUM_KEY_BRACKET_LEFT", VELLUM_KEY_BRACKET_LEFT),
            ("VELLUM_KEY_BRACKET_RIGHT", VELLUM_KEY_BRACKET_RIGHT),
            ("VELLUM_KEY_BACKSLASH", VELLUM_KEY_BACKSLASH),
            ("VELLUM_KEY_CONTROL", VELLUM_KEY_CONTROL),
            ("VELLUM_KEY_UP", VELLUM_KEY_UP),
            ("VELLUM_REQUEST_RELOAD", VELLUM_REQUEST_RELOAD),
            ("VELLUM_REQUEST_SET_CURSOR", VELLUM_REQUEST_SET_CURSOR),
            ("VELLUM_REQUEST_ATTENTION", VELLUM_REQUEST_ATTENTION),
            ("VELLUM_REQUEST_SET_TITLE", VELLUM_REQUEST_SET_TITLE),
            ("VELLUM_CURSOR_DEFAULT", VELLUM_CURSOR_DEFAULT),
            ("VELLUM_CURSOR_POINTER", VELLUM_CURSOR_POINTER),
            ("VELLUM_CURSOR_TEXT", VELLUM_CURSOR_TEXT),
            ("VELLUM_CURSOR_GRAB", VELLUM_CURSOR_GRAB),
            ("VELLUM_CURSOR_GRABBING", VELLUM_CURSOR_GRABBING),
            ("VELLUM_CURSOR_NOT_ALLOWED", VELLUM_CURSOR_NOT_ALLOWED),
            ("VELLUM_CURSOR_HIDDEN", VELLUM_CURSOR_HIDDEN),
            ("VELLUM_WINDOW_WIN32", VELLUM_WINDOW_WIN32),
            ("VELLUM_WINDOW_XLIB", VELLUM_WINDOW_XLIB),
            ("VELLUM_WINDOW_WAYLAND", VELLUM_WINDOW_WAYLAND),
            ("VELLUM_WHEEL_LINES", VELLUM_WHEEL_LINES),
        ];
        for (name, value) in ours {
            assert_eq!(constant(name), value, "{name}");
        }
    }

    #[test]
    fn a_different_major_is_refused_and_a_higher_minor_is_not() {
        assert!(check_version(INTERFACE_MAJOR << 16).is_ok());
        assert!(check_version(INTERFACE_MAJOR << 16 | 7).is_ok());
        assert!(check_version((INTERFACE_MAJOR + 1) << 16).is_err());
        assert!(check_version(0).is_err());
    }

    #[test]
    fn the_structs_have_the_headers_sizes() {
        // Sizes on a 64-bit target, as the header's fields lay out in C.
        assert_eq!(size_of::<VellumConfig>(), 144);
        assert_eq!(size_of::<VellumWake>(), 24);
        assert_eq!(size_of::<VellumWindowSettings>(), 12);
        assert_eq!(size_of::<VellumPadTuning>(), 24);
        assert_eq!(size_of::<VellumPadEvent>(), 20);
        assert_eq!(size_of::<VellumPointer>(), 36);
        assert_eq!(size_of::<VellumKey>(), 12);
        assert_eq!(size_of::<VellumKeyCode>(), 12);
        assert_eq!(size_of::<VellumRequest>(), 32);
        assert_eq!(size_of::<VellumInsets>(), 16);
    }
}
