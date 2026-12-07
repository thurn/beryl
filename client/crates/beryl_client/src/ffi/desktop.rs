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
    BERYL_PAD_BUTTON_DOWN, BERYL_PAD_BUTTON_UP, BERYL_PAD_CONNECTED, BERYL_PAD_DIRECTION,
    BERYL_PAD_DIRECTION_DOWN, BERYL_PAD_DIRECTION_LEFT, BERYL_PAD_DIRECTION_RIGHT,
    BERYL_PAD_DIRECTION_UP, BERYL_PAD_DISCONNECTED, BERYL_PAD_PHASE_DOWN, BERYL_PAD_PHASE_REPEAT,
    BERYL_PAD_PHASE_UP, BERYL_PAD_SCROLL, BERYL_PAD_STICK_DPAD, BERYL_PAD_STICK_LEFT,
    BERYL_STATUS_FAILED, BERYL_STATUS_OK, BerylClient, BerylPadEvent, BerylPadTuning,
    BerylWindowSettings, optional, shielded, with_client,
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
pub extern "C" fn beryl_client_start_error() -> *const c_char {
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
pub unsafe extern "C" fn beryl_client_window_settings(
    app: *mut BerylClient,
    out: *mut BerylWindowSettings,
) -> u32 {
    // SAFETY: the caller supplied the live client and writable output.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            let (mode, (width, height)) = app.surface_host.client().window_setting();
            out.write(BerylWindowSettings {
                width,
                height,
                fullscreen: mode == WindowMode::Fullscreen,
            });
            BERYL_STATUS_OK
        })
    }
}

/// The player used the host's fullscreen shortcut.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_fullscreen(app: *mut BerylClient, fullscreen: bool) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe { send(app, Input::Fullscreen(fullscreen)) }
}

/// The player finished resizing the window, whose size is in logical points.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_window_size(
    app: *mut BerylClient,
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
pub unsafe extern "C" fn beryl_client_display_hz(app: *mut BerylClient, hz: f32) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            app.surface_host.set_display_hz(hz);
            BERYL_STATUS_OK
        })
    }
}

/// Writes the library's controller tuning to `out`.
///
/// # Safety
///
/// `app` must be live and on its owning thread. `out` must be writable for one value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_pad_tuning(
    app: *mut BerylClient,
    out: *mut BerylPadTuning,
) -> u32 {
    // SAFETY: the caller supplied the live client and writable output.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            let pad = &app.surface_host.client().data().input.pad;
            out.write(BerylPadTuning {
                dead_zone: pad.dead_zone,
                hysteresis: pad.hysteresis,
                repeat_delay_ms: pad.repeat_delay_ms,
                repeat_interval_ms: pad.repeat_interval_ms,
            });
            BERYL_STATUS_OK
        })
    }
}

/// A desktop controller event. Unnamed values are ignored.
///
/// # Safety
///
/// `app` must be live and on its owning thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_pad(app: *mut BerylClient, event: BerylPadEvent) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            if let Some(event) = pad_event(event) {
                app.surface_host
                    .send(app_client::Input::Device(Input::Pad(event)));
            }
            BERYL_STATUS_OK
        })
    }
}

unsafe fn send(app: *mut BerylClient, input: Input) -> u32 {
    // SAFETY: the caller's promise about the client.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            app.surface_host.send(app_client::Input::Device(input));
            BERYL_STATUS_OK
        })
    }
}

fn pad_event(event: BerylPadEvent) -> Option<PadEvent> {
    let button = || PadButton::ALL.get(event.control as usize).copied();
    Some(match event.kind {
        BERYL_PAD_CONNECTED => PadEvent::Connected,
        BERYL_PAD_DISCONNECTED => PadEvent::Disconnected,
        BERYL_PAD_BUTTON_DOWN => PadEvent::Down(button()?),
        BERYL_PAD_BUTTON_UP => PadEvent::Up(button()?),
        BERYL_PAD_SCROLL if event.points.is_finite() => PadEvent::Scroll(event.points),
        BERYL_PAD_DIRECTION => PadEvent::Move(PadMove {
            stick: match event.stick {
                BERYL_PAD_STICK_DPAD => PadStick::DPad,
                BERYL_PAD_STICK_LEFT => PadStick::LeftStick,
                _ => return None,
            },
            direction: match event.control {
                BERYL_PAD_DIRECTION_UP => PadDirection::Up,
                BERYL_PAD_DIRECTION_DOWN => PadDirection::Down,
                BERYL_PAD_DIRECTION_LEFT => PadDirection::Left,
                BERYL_PAD_DIRECTION_RIGHT => PadDirection::Right,
                _ => return None,
            },
            phase: match event.phase {
                BERYL_PAD_PHASE_DOWN => NavPhase::Down,
                BERYL_PAD_PHASE_REPEAT => NavPhase::Repeat,
                BERYL_PAD_PHASE_UP => NavPhase::Up,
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
pub unsafe extern "C" fn beryl_crash_monitor(socket: *const c_char) -> u32 {
    shielded(BERYL_STATUS_FAILED, || {
        // SAFETY: the caller's promise about the string.
        let Some(socket) = (unsafe { optional(socket) }) else {
            return BERYL_STATUS_FAILED;
        };
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        match beryl_telemetry::minidump::serve(Path::new(&socket)) {
            Ok(()) => BERYL_STATUS_OK,
            Err(error) => {
                super::report(&error);
                BERYL_STATUS_FAILED
            }
        }
        #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
        {
            let _ = socket;
            BERYL_STATUS_FAILED
        }
    })
}
