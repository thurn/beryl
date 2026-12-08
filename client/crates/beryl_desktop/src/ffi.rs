//! The library's C interface as this host was built against it: the types and functions that
//! `client/crates/beryl_client/include/beryl_client.h` declares, written again here because the
//! host links no other Beryl crate. A test reads the header and compares each function's name
//! and number of arguments with [`Api`]'s table, and each struct's size with the header's fields.
//!
//! [`Api::load`] opens a library, checks its interface version and resolves every function by
//! name. The library is never unloaded: closing a client stops its threads, and the mapping
//! stays until the process ends.
#![expect(
    unsafe_code,
    reason = "the C interface: loading a library and calling its functions"
)]

use std::ffi::{c_char, c_void};

use crate::library::ValidatedLibrary;

/// The interface major this host speaks. A library with another major is refused.
pub const INTERFACE_MAJOR: u32 = 2;

pub const BERYL_STATUS_FAILED: u32 = 1;

pub const BERYL_MODE_COMPUTER: u32 = 1;

#[cfg(test)]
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

pub const BERYL_POINTER_MOUSE: u32 = 0;
pub const BERYL_POINTER_TOUCH: u32 = 1;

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

pub const BERYL_KEY_A: u32 = 0;
pub const BERYL_KEY_DIGIT0: u32 = 26;
pub const BERYL_KEY_ENTER: u32 = 36;
pub const BERYL_KEY_ESCAPE: u32 = 37;
pub const BERYL_KEY_SPACE: u32 = 38;
pub const BERYL_KEY_TAB: u32 = 39;
pub const BERYL_KEY_BACKSPACE: u32 = 40;
pub const BERYL_KEY_DELETE: u32 = 41;
pub const BERYL_KEY_ARROW_UP: u32 = 42;
pub const BERYL_KEY_ARROW_DOWN: u32 = 43;
pub const BERYL_KEY_ARROW_LEFT: u32 = 44;
pub const BERYL_KEY_ARROW_RIGHT: u32 = 45;
pub const BERYL_KEY_BACK: u32 = 46;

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

#[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "macOS only"))]
pub const BERYL_WINDOW_APPKIT_VIEW: u32 = 0;
#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "Windows only")
)]
pub const BERYL_WINDOW_WIN32: u32 = 1;
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "Linux only")
)]
pub const BERYL_WINDOW_XLIB: u32 = 2;
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "Linux only")
)]
pub const BERYL_WINDOW_WAYLAND: u32 = 3;

pub const BERYL_WHEEL_PIXELS: u32 = 0;
pub const BERYL_WHEEL_LINES: u32 = 1;

/// The library's client, which only the library reads.
#[repr(C)]
pub struct BerylClient {
    _opaque: [u8; 0],
}

/// The wake callback: called with the context and the generation it was given.
pub type WakeFn = unsafe extern "C" fn(context: *mut c_void, generation: u64);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BerylConfig {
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
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BerylInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BerylWake {
    pub kind: u32,
    pub at: u64,
    pub hz: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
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

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BerylKey {
    pub code: u32,
    pub phase: u32,
    pub modifiers: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BerylRequest {
    pub kind: u32,
    pub haptic: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: *const c_char,
}

impl Default for BerylRequest {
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
        beryl_interface_version() -> u32;
        beryl_build_info() -> *const c_char;
        beryl_threads_running() -> u32;
        beryl_client_new(*const BerylConfig) -> *mut BerylClient;
        beryl_client_status(*mut BerylClient) -> u32;
        beryl_client_surface(*mut BerylClient, *mut c_void, u32, u32, f32, BerylInsets) -> u32;
        beryl_client_surface_window(
            *mut BerylClient, u32, *mut c_void, *mut c_void, u32, u32, f32, BerylInsets
        ) -> u32;
        beryl_client_offscreen(*mut BerylClient, u32, u32) -> u32;
        beryl_client_surface_lost(*mut BerylClient) -> u32;
        beryl_client_pointer(*mut BerylClient, BerylPointer);
        beryl_client_pointer_wheel(*mut BerylClient, BerylPointer, u32) -> u32;
        beryl_client_key(*mut BerylClient, BerylKey);
        beryl_client_text(*mut BerylClient, *const c_char) -> u32;
        beryl_client_text_insert(*mut BerylClient, *const c_char) -> u32;
        beryl_client_text_preedit(*mut BerylClient, *const c_char) -> u32;
        beryl_client_paste(*mut BerylClient, *const c_char) -> u32;
        beryl_client_lifecycle(*mut BerylClient, u32) -> u32;
        beryl_client_frame(*mut BerylClient, u64) -> BerylWake;
        beryl_client_next_request(*mut BerylClient, *mut BerylRequest) -> bool;
        beryl_client_handoff(*mut BerylClient, *mut c_char, u32) -> u32;
        beryl_client_close(*mut BerylClient);
    }
    optional {
        beryl_client_reduce_motion(*mut BerylClient, bool) -> u32;
        beryl_client_language(*mut BerylClient, *const c_char) -> u32;
        beryl_client_new_with_language(*const BerylConfig, *const c_char) -> *mut BerylClient;
        beryl_client_start_error() -> *const c_char;
        beryl_client_window_settings(*mut BerylClient, *mut BerylWindowSettings) -> u32;
        beryl_client_fullscreen(*mut BerylClient, bool) -> u32;
        beryl_client_window_size(*mut BerylClient, u32, u32) -> u32;
        beryl_client_display_hz(*mut BerylClient, f32) -> u32;
        beryl_client_pad_tuning(*mut BerylClient, *mut BerylPadTuning) -> u32;
        beryl_client_pad(*mut BerylClient, BerylPadEvent) -> u32;
        beryl_crash_monitor(*const c_char) -> u32;
        beryl_client_frame_window(*mut BerylClient, u64, bool) -> BerylWake;
    }
}

impl Api {
    /// Opens the validated library, checks that its interface major is [`INTERFACE_MAJOR`] and
    /// resolves its functions. The library stays loaded until the process ends.
    pub fn load(validated: &ValidatedLibrary) -> Result<Api, String> {
        let path = validated.library();
        // SAFETY: loading runs the library's initializers. `ValidatedLibrary` guarantees that a
        // downloaded version passed manifest signature, base-file integrity, and path-containment
        // checks, and that a packaged seed resolved inside its platform install anchor.
        let library = unsafe { libloading::Library::new(path) }
            .map_err(|error| format!("{} did not load: {error}", path.display()))?;
        // SAFETY: every version of the library exports `beryl_interface_version` taking nothing
        // and returning a `uint32_t`, so it can be called before anything else is trusted.
        let version = unsafe {
            let symbol = library
                .get::<unsafe extern "C" fn() -> u32>(b"beryl_interface_version\0")
                .map_err(|error| format!("{} has no interface version: {error}", path.display()))?;
            symbol()
        };
        check_version(version)?;
        // SAFETY: a library of this major exports these functions with these signatures.
        let api = unsafe { Api::resolve(&library) }?;
        // Never unloaded: a closed client's code may still be on a stack, and a swap loads the
        // next version from a different path.
        std::mem::forget(library);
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

    const HEADER: &str = include_str!("../../beryl_client/include/beryl_client.h");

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
            if !name.starts_with("beryl_") || declaration.contains("(*") {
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
        assert_eq!(define("BERYL_INTERFACE_MAJOR"), INTERFACE_MAJOR);
        assert_eq!(
            define("BERYL_INTERFACE_MINOR"),
            4,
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
            ("BERYL_STATUS_FAILED", BERYL_STATUS_FAILED),
            ("BERYL_MODE_COMPUTER", BERYL_MODE_COMPUTER),
            ("BERYL_WAKE_NEVER", BERYL_WAKE_NEVER),
            ("BERYL_LOW_MEMORY", BERYL_LOW_MEMORY),
            ("BERYL_UNFOCUSED", BERYL_UNFOCUSED),
            ("BERYL_FOCUSED", BERYL_FOCUSED),
            ("BERYL_PAD_DIRECTION", BERYL_PAD_DIRECTION),
            ("BERYL_PAD_BUTTON_RIGHT_STICK", BERYL_PAD_BUTTON_RIGHT_STICK),
            ("BERYL_PAD_PHASE_REPEAT", BERYL_PAD_PHASE_REPEAT),
            ("BERYL_PHASE_WHEEL", BERYL_PHASE_WHEEL),
            ("BERYL_BUTTON_NONE", BERYL_BUTTON_NONE),
            ("BERYL_COMMAND", BERYL_COMMAND),
            ("BERYL_KEY_DIGIT0", BERYL_KEY_DIGIT0),
            ("BERYL_KEY_BACK", BERYL_KEY_BACK),
            ("BERYL_KEY_UP", BERYL_KEY_UP),
            ("BERYL_REQUEST_RELOAD", BERYL_REQUEST_RELOAD),
            ("BERYL_WINDOW_WIN32", BERYL_WINDOW_WIN32),
            ("BERYL_WINDOW_XLIB", BERYL_WINDOW_XLIB),
            ("BERYL_WINDOW_WAYLAND", BERYL_WINDOW_WAYLAND),
            ("BERYL_WHEEL_LINES", BERYL_WHEEL_LINES),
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
        assert_eq!(size_of::<BerylConfig>(), 128);
        assert_eq!(size_of::<BerylWake>(), 24);
        assert_eq!(size_of::<BerylWindowSettings>(), 12);
        assert_eq!(size_of::<BerylPadTuning>(), 24);
        assert_eq!(size_of::<BerylPadEvent>(), 20);
        assert_eq!(size_of::<BerylPointer>(), 36);
        assert_eq!(size_of::<BerylKey>(), 12);
        assert_eq!(size_of::<BerylRequest>(), 32);
        assert_eq!(size_of::<BerylInsets>(), 16);
    }
}
