//! Desktop services carried by the optional exports of the C interface.
#![expect(
    unsafe_code,
    reason = "the C interface writes to caller-owned output pointers"
)]

use std::cell::RefCell;
use std::ffi::{CString, c_char};
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use std::path::Path;

use app_client::settings::WindowMode;
use kit_ui::input::{Input, NavPhase, PadButton, PadDirection, PadEvent, PadMove, PadStick};

use super::{
    VELLUM_PAD_BUTTON_DOWN, VELLUM_PAD_BUTTON_UP, VELLUM_PAD_CONNECTED, VELLUM_PAD_DIRECTION,
    VELLUM_PAD_DIRECTION_DOWN, VELLUM_PAD_DIRECTION_LEFT, VELLUM_PAD_DIRECTION_RIGHT,
    VELLUM_PAD_DIRECTION_UP, VELLUM_PAD_DISCONNECTED, VELLUM_PAD_PHASE_DOWN,
    VELLUM_PAD_PHASE_REPEAT, VELLUM_PAD_PHASE_UP, VELLUM_PAD_SCROLL, VELLUM_PAD_STICK_DPAD,
    VELLUM_PAD_STICK_LEFT, VELLUM_STATUS_FAILED, VELLUM_STATUS_OK, VellumClient, VellumPadEvent,
    VellumPadTuning, VellumWindowSettings, optional, shielded, with_client,
};

thread_local! {
    static START_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

pub(super) fn start_error(error: Option<&str>) {
    START_ERROR.with(|last| {
        last.replace(error.map(|text| CString::new(text.replace('\0', "")).unwrap_or_default()));
    });
}

/// The latest startup or surface error on this thread. The string lives until the next startup
/// or surface call on this thread, and may be NULL.
#[unsafe(no_mangle)]
pub extern "C" fn vellum_client_start_error() -> *const c_char {
    shielded(std::ptr::null(), || {
        START_ERROR.with(|last| {
            last.borrow()
                .as_ref()
                .map_or(std::ptr::null(), |text| text.as_ptr())
        })
    })
}

/// Writes the player's current window mode and windowed size to `out`.
///
/// # Safety
///
/// `app` must be live and on its owning thread. `out` must be writable for one value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_window_settings(
    app: *mut VellumClient,
    out: *mut VellumWindowSettings,
) -> u32 {
    // SAFETY: the caller supplied the live client and writable output.
    unsafe {
        with_client(app, VELLUM_STATUS_FAILED, |app| {
            let (mode, (width, height)) = app.surface_host.client().window_setting();
            out.write(VellumWindowSettings {
                width,
                height,
                fullscreen: mode == WindowMode::Fullscreen,
            });
            VELLUM_STATUS_OK
        })
    }
}

/// The player used the host's fullscreen shortcut.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_fullscreen(app: *mut VellumClient, fullscreen: bool) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe { send(app, Input::Fullscreen(fullscreen)) }
}

/// The player finished resizing the window, whose size is in logical points.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_window_size(
    app: *mut VellumClient,
    width: u32,
    height: u32,
) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe { send(app, Input::WindowSize { width, height }) }
}

/// The display now containing the window runs at `hz`.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_display_hz(app: *mut VellumClient, hz: f32) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe {
        with_client(app, VELLUM_STATUS_FAILED, |app| {
            app.surface_host.set_display_hz(hz);
            VELLUM_STATUS_OK
        })
    }
}

/// Writes the library's controller tuning to `out`.
///
/// # Safety
///
/// `app` must be live and on its owning thread. `out` must be writable for one value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_pad_tuning(
    app: *mut VellumClient,
    out: *mut VellumPadTuning,
) -> u32 {
    // SAFETY: the caller supplied the live client and writable output.
    unsafe {
        with_client(app, VELLUM_STATUS_FAILED, |app| {
            let pad = &app.surface_host.client().data().input.pad;
            out.write(VellumPadTuning {
                dead_zone: pad.dead_zone,
                hysteresis: pad.hysteresis,
                repeat_delay_ms: pad.repeat_delay_ms,
                repeat_interval_ms: pad.repeat_interval_ms,
            });
            VELLUM_STATUS_OK
        })
    }
}

/// A desktop controller event. Unnamed values are ignored.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_pad(app: *mut VellumClient, event: VellumPadEvent) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe {
        with_client(app, VELLUM_STATUS_FAILED, |app| {
            if let Some(event) = pad_event(event) {
                app.surface_host
                    .send(app_client::Input::Device(Input::Pad(event)));
            }
            VELLUM_STATUS_OK
        })
    }
}

unsafe fn send(app: *mut VellumClient, input: Input) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe {
        with_client(app, VELLUM_STATUS_FAILED, |app| {
            app.surface_host.send(app_client::Input::Device(input));
            VELLUM_STATUS_OK
        })
    }
}

fn pad_event(event: VellumPadEvent) -> Option<PadEvent> {
    let button = || PadButton::ALL.get(event.control as usize).copied();
    Some(match event.kind {
        VELLUM_PAD_CONNECTED => PadEvent::Connected,
        VELLUM_PAD_DISCONNECTED => PadEvent::Disconnected,
        VELLUM_PAD_BUTTON_DOWN => PadEvent::Down(button()?),
        VELLUM_PAD_BUTTON_UP => PadEvent::Up(button()?),
        VELLUM_PAD_SCROLL if event.points.is_finite() => PadEvent::Scroll(event.points),
        VELLUM_PAD_DIRECTION => PadEvent::Move(PadMove {
            stick: match event.stick {
                VELLUM_PAD_STICK_DPAD => PadStick::DPad,
                VELLUM_PAD_STICK_LEFT => PadStick::LeftStick,
                _ => return None,
            },
            direction: match event.control {
                VELLUM_PAD_DIRECTION_UP => PadDirection::Up,
                VELLUM_PAD_DIRECTION_DOWN => PadDirection::Down,
                VELLUM_PAD_DIRECTION_LEFT => PadDirection::Left,
                VELLUM_PAD_DIRECTION_RIGHT => PadDirection::Right,
                _ => return None,
            },
            phase: match event.phase {
                VELLUM_PAD_PHASE_DOWN => NavPhase::Down,
                VELLUM_PAD_PHASE_REPEAT => NavPhase::Repeat,
                VELLUM_PAD_PHASE_UP => NavPhase::Up,
                _ => return None,
            },
        }),
        _ => return None,
    })
}

/// Runs the crash monitor in the host's child process, without starting an app.
///
/// # Safety
///
/// `socket` must be NULL or readable as a NUL-terminated UTF-8 path for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_crash_monitor(socket: *const c_char) -> u32 {
    shielded(VELLUM_STATUS_FAILED, || {
        // SAFETY: the caller's promise about the string.
        let Some(socket) = (unsafe { optional(socket) }) else {
            return VELLUM_STATUS_FAILED;
        };
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        match vellum_telemetry::minidump::serve(Path::new(&socket)) {
            Ok(()) => VELLUM_STATUS_OK,
            Err(error) => {
                super::report(&error);
                VELLUM_STATUS_FAILED
            }
        }
        #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
        {
            let _ = socket;
            VELLUM_STATUS_FAILED
        }
    })
}

/// Checks, in the host's child process and without starting an app, whether this build
/// resumes the saved game at `save` exactly as it was played
/// ([`vellum_session::check_resume`]), with the card store of the version folder
/// `version_dir`. Why it does not goes to standard error, which the library that started the
/// child reads.
///
/// # Safety
///
/// `save` and `version_dir` must each be NULL or readable as a NUL-terminated UTF-8 path for
/// this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_check_resume(
    save: *const c_char,
    version_dir: *const c_char,
) -> u32 {
    shielded(VELLUM_STATUS_FAILED, || {
        // SAFETY: the caller's promise about the strings.
        let (Some(save), Some(version_dir)) =
            (unsafe { optional(save) }, unsafe { optional(version_dir) })
        else {
            return VELLUM_STATUS_FAILED;
        };
        let checked = super::new::load_card_store(true, Some(Path::new(&version_dir)))
            .and_then(|()| vellum_session::check_resume(&vellum_cards::CARDS, Path::new(&save)));
        match checked {
            Ok(()) => VELLUM_STATUS_OK,
            Err(error) => {
                eprintln!("{error}");
                VELLUM_STATUS_FAILED
            }
        }
    })
}
