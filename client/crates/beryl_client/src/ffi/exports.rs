//! Every C function but `beryl_client_new`. Each catches a panic: one that takes a client runs
//! through `with_client`, and one that takes none through `shielded`.

use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::OnceLock;

use beryl_render::Native;
use kit_frame::frame::Wake;
use kit_ui::input::{Lifecycle, TextChange};

use super::{
    BERYL_INTERFACE_MAJOR, BERYL_INTERFACE_MINOR, BERYL_LOW_MEMORY, BERYL_RESUMED,
    BERYL_STATUS_FAILED, BERYL_STATUS_OK, BERYL_SUSPENDED, BERYL_WAKE_AT, BERYL_WAKE_NEVER,
    BERYL_WAKE_NOW, BERYL_WHEEL_LINES, BERYL_WHEEL_PIXELS, BERYL_WINDOW_APPKIT_VIEW,
    BERYL_WINDOW_WAYLAND, BERYL_WINDOW_WIN32, BERYL_WINDOW_XLIB, BerylClient, BerylInsets,
    BerylKey, BerylPointer, BerylRequest, BerylWake, key_from_c, optional, pointer_from_c, report,
    request_to_c, shielded, surface_from_c, with_client,
};

/// What `beryl_client_frame` returns for a failed client: no frame is wanted.
const NO_WAKE: BerylWake = BerylWake {
    kind: BERYL_WAKE_NEVER,
    at: 0,
    hz: 0.0,
};

/// `BERYL_STATUS_OK` when `ok`, else `BERYL_STATUS_FAILED`.
fn status(ok: bool) -> u32 {
    if ok {
        BERYL_STATUS_OK
    } else {
        BERYL_STATUS_FAILED
    }
}

impl BerylClient {
    /// The host's surface, which must stay valid until `surface_lost`. Returns
    /// `BERYL_STATUS_FAILED`, after writing why to the error log, when it cannot be attached.
    #[allow(unsafe_code)]
    pub(super) fn surface(
        &mut self,
        native: Native,
        width: u32,
        height: u32,
        scale: f32,
        safe: BerylInsets,
    ) -> u32 {
        let (scale, safe_area) = surface_from_c(scale, safe);
        // SAFETY: each caller passes a surface the host keeps valid until `surface_lost`.
        let attached = unsafe {
            self.surface_host
                .surface(native, width, height, scale, safe_area)
        };
        super::services::start_error(attached.as_ref().err().map(String::as_str));
        if let Err(error) = &attached {
            report(error);
        }
        status(attached.is_ok())
    }

    fn frame(&mut self, now: u64, fullscreen: bool) -> BerylWake {
        let wake = self.surface_host.frame_with_assets(
            now,
            self.computer && fullscreen,
            |client, host_assets| {
                if let (Some(updater), Some(assets)) = (&self.updater, &mut self.locale_assets) {
                    assets.update(updater, client, host_assets);
                }
            },
        );
        let (kind, at) = match wake {
            Wake::Now => (BERYL_WAKE_NOW, 0),
            Wake::At(at) => (BERYL_WAKE_AT, at),
            Wake::Never => (BERYL_WAKE_NEVER, 0),
        };
        BerylWake {
            kind,
            at,
            hz: self.surface_host.hz(),
        }
    }

    fn lifecycle(&mut self, event: u32) {
        let lifecycle = match event {
            BERYL_SUSPENDED => Lifecycle::Suspended,
            BERYL_RESUMED => Lifecycle::Resumed,
            BERYL_LOW_MEMORY => Lifecycle::LowMemory,
            super::BERYL_UNFOCUSED => Lifecycle::Focused(false),
            super::BERYL_FOCUSED => Lifecycle::Focused(true),
            _ => return,
        };
        self.surface_host.lifecycle(lifecycle);
    }

    /// The next request the platform carries out, skipping those the app keeps.
    pub(super) fn next_request(&mut self) -> Option<BerylRequest> {
        while let Some(request) = self.surface_host.next_request() {
            if matches!(request, app_client::command::Request::Reload) {
                if !self.computer {
                    continue;
                }
                report("the graphics device was lost; requesting a reload");
            }
            if let Some(out) = request_to_c(&request, &mut self.request_text) {
                return Some(out);
            }
        }
        None
    }
}

const INTERFACE_VERSION: u32 = (BERYL_INTERFACE_MAJOR << 16) | BERYL_INTERFACE_MINOR;
const SAVE_FORMAT: u8 = beryl_session::replay::FORMAT_VERSION;

#[repr(C)]
struct ReleaseFacts {
    marker: [u8; 16],
    interface: [u8; 4],
    save_format: [u8; 4],
}

/// The marker and two little-endian u32s read by the release tool on a cross-build host.
/// Exporting the record keeps it in the linked library when symbols are stripped.
#[allow(unsafe_code)]
#[unsafe(export_name = "beryl_release_facts")]
static RELEASE_FACTS: ReleaseFacts = ReleaseFacts {
    marker: *b"BERYL-FACTS-v1:\0",
    interface: INTERFACE_VERSION.to_le_bytes(),
    save_format: [SAVE_FORMAT, 0, 0, 0],
};

/// The interface's version, `BERYL_INTERFACE_MAJOR << 16 | BERYL_INTERFACE_MINOR`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beryl_interface_version() -> u32 {
    shielded(0, || INTERFACE_VERSION)
}

/// Facts about this build, as a static NUL-terminated JSON object: the commit it was built
/// from and the version numbers of the files it reads and writes, which decide whether another
/// version can share them. Takes no client, so it may be called before `beryl_client_new` and
/// after `beryl_client_close`. NULL only if building the text panicked.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beryl_build_info() -> *const c_char {
    static INFO: OnceLock<CString> = OnceLock::new();
    shielded(std::ptr::null(), || {
        INFO.get_or_init(|| {
            let info = serde_json::json!({
                "commit": env!("BERYL_COMMIT"),
                "save_format": SAVE_FORMAT,
                "table_format": beryl_table::save::FORMAT,
                "settings_version": crate::settings::VERSION,
            });
            CString::new(info.to_string()).unwrap_or_default()
        })
        .as_ptr()
    })
}

/// The number of threads this library started that are still running. Threads the system's
/// audio and graphics frameworks start are not counted.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn beryl_threads_running() -> u32 {
    shielded(0, || {
        u32::try_from(beryl_host::registry::running().len()).unwrap_or(u32::MAX)
    })
}

/// `BERYL_STATUS_FAILED` once a call with `app` has panicked, or when `app` is NULL, else
/// `BERYL_STATUS_OK`. A host calls it after `beryl_client_frame`, which returns no status.
///
/// # Safety
///
/// `app` must be NULL or come from `beryl_client_new` and not be closed.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_status(app: *mut BerylClient) -> u32 {
    // SAFETY: the caller's promise, passed on.
    unsafe { with_client(app, BERYL_STATUS_FAILED, |_| BERYL_STATUS_OK) }
}

/// The host has a surface to draw in: on iOS a `CAMetalLayer`, `width` by `height` physical
/// pixels at `scale` pixels per point. `BERYL_STATUS_FAILED` when it is NULL or cannot be
/// attached.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`. `native_surface` must be a live `CAMetalLayer` that the
/// host keeps until it calls `beryl_client_surface_lost`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_surface(
    app: *mut BerylClient,
    native_surface: *mut c_void,
    width: u32,
    height: u32,
    scale: f32,
    safe_area: BerylInsets,
) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            let Some(layer) = NonNull::new(native_surface) else {
                return BERYL_STATUS_FAILED;
            };
            app.surface(Native::MetalLayer(layer), width, height, scale, safe_area)
        })
    }
}

/// A desktop host's window to draw in, `width` by `height` physical pixels at `scale` pixels
/// per point: for `BERYL_WINDOW_APPKIT_VIEW` `handle` is the `CAMetalLayer` the host made for
/// its layer-backed view, for `BERYL_WINDOW_WIN32` `handle` is the `HWND` and `handle2` its
/// `HINSTANCE`, for `BERYL_WINDOW_XLIB` `handle` is the X11 `Window` XID cast to a pointer and
/// `handle2` the `Display *` or NULL, and for `BERYL_WINDOW_WAYLAND` `handle` is the
/// `wl_surface *` and `handle2` the `wl_display *`. The first call makes the renderer. A later call with the surface still attached
/// takes a new size, scale or insets, and one after `beryl_client_surface_lost` attaches the
/// window again. `BERYL_STATUS_FAILED` when `kind` names nothing, a handle is NULL, or the
/// window cannot be attached.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`. The handles must name a live layer or window of
/// `kind` that the host keeps until it calls `beryl_client_surface_lost` or
/// `beryl_client_close`.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_surface_window(
    app: *mut BerylClient,
    kind: u32,
    handle: *mut c_void,
    handle2: *mut c_void,
    width: u32,
    height: u32,
    scale: f32,
    insets: BerylInsets,
) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            let native = match (kind, NonNull::new(handle), NonNull::new(handle2)) {
                (BERYL_WINDOW_APPKIT_VIEW, Some(layer), _) => Native::MetalLayer(layer),
                (BERYL_WINDOW_WIN32, Some(hwnd), Some(hinstance)) => {
                    Native::Win32 { hwnd, hinstance }
                }
                (BERYL_WINDOW_XLIB, Some(window), display) => Native::Xlib {
                    // The XID travels in the pointer's bits.
                    window: window.as_ptr().addr() as std::ffi::c_ulong,
                    display,
                },
                (BERYL_WINDOW_WAYLAND, Some(surface), Some(display)) => {
                    Native::Wayland { surface, display }
                }
                _ => return BERYL_STATUS_FAILED,
            };
            app.surface(native, width, height, scale, insets)
        })
    }
}

/// The host lost its surface, or may no longer draw in it.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_surface_lost(app: *mut BerylClient) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            app.surface_host.surface_lost();
            #[cfg(target_os = "android")]
            {
                app.window = None;
            }
            BERYL_STATUS_OK
        })
    }
}

/// Sends the system's reduce-motion preference, including before a surface is attached.
///
/// # Safety
///
/// `app` must come from `beryl_client_new` and be used on its owning thread.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_reduce_motion(app: *mut BerylClient, reduced: bool) -> u32 {
    // SAFETY: the caller's promise, passed on.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            app.surface_host
                .send(beryl_host::reduce_motion_input(reduced));
            BERYL_STATUS_OK
        })
    }
}

/// Reports suspension (`BERYL_SUSPENDED`), resumption (`BERYL_RESUMED`), low memory
/// (`BERYL_LOW_MEMORY`), or window focus (`BERYL_FOCUSED` and `BERYL_UNFOCUSED`).
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_lifecycle(app: *mut BerylClient, event: u32) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            app.lifecycle(event);
            BERYL_STATUS_OK
        })
    }
}

/// The display is ready for a frame at `now_nanoseconds`, the platform's monotonic time. Draws
/// one if one is wanted, and says when the next is. A failed client wants none, at a rate of 0.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_frame(
    app: *mut BerylClient,
    now_nanoseconds: u64,
) -> BerylWake {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe { with_client(app, NO_WAKE, |app| app.frame(now_nanoseconds, false)) }
}

/// Draws as [`beryl_client_frame`], with the desktop window's actual fullscreen state so the
/// saved resolution can scale the render target within the full-size surface.
///
/// # Safety
///
/// `app` must come from `beryl_client_new` and be used on its owning thread.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_frame_window(
    app: *mut BerylClient,
    now_nanoseconds: u64,
    fullscreen: bool,
) -> BerylWake {
    // SAFETY: the caller's promise, passed on.
    unsafe { with_client(app, NO_WAKE, |app| app.frame(now_nanoseconds, fullscreen)) }
}

/// A mouse, touch or pen event. One whose id is over 255 or whose kind, phase, button or
/// modifier bits name nothing is dropped, as is any before the first surface.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_pointer(app: *mut BerylClient, event: BerylPointer) {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, (), |app| {
            if let Some(pointer) = pointer_from_c(event) {
                app.surface_host.pointer(pointer);
            }
        });
    }
}

/// A pointer event whose wheel movement is in `unit`: `BERYL_WHEEL_PIXELS` for points, or
/// `BERYL_WHEEL_LINES` for lines, which the library turns into points with its own data.
/// `BERYL_STATUS_FAILED` for a unit no constant names; otherwise as `beryl_client_pointer`.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_pointer_wheel(
    app: *mut BerylClient,
    event: BerylPointer,
    unit: u32,
) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            let scale = match unit {
                BERYL_WHEEL_PIXELS => 1.0,
                BERYL_WHEEL_LINES => app.surface_host.wheel_notch_points(),
                _ => return BERYL_STATUS_FAILED,
            };
            let mut pointer = event;
            pointer.wheel_x *= scale;
            pointer.wheel_y *= scale;
            if let Some(pointer) = pointer_from_c(pointer) {
                app.surface_host.pointer(pointer);
            }
            BERYL_STATUS_OK
        })
    }
}

/// A key event. One whose code, phase or modifier bits name nothing is dropped, as is any
/// before the first surface.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_key(app: *mut BerylClient, event: BerylKey) {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, (), |app| {
            if let Some(key) = key_from_c(event) {
                app.surface_host.key(key);
            }
        });
    }
}

/// Hands the client the text change `change` makes of the host's UTF-8 string, or does nothing
/// for NULL.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`, and `utf8` be NULL or valid and NUL-terminated for the
/// length of the call.
#[allow(unsafe_code)]
unsafe fn text_change(
    app: *mut BerylClient,
    utf8: *const c_char,
    change: fn(String) -> TextChange,
) -> u32 {
    // SAFETY: the caller's promises.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            if let Some(text) = optional(utf8) {
                app.surface_host.text_change(change(text));
            }
            BERYL_STATUS_OK
        })
    }
}

/// The edited field's whole new contents, UTF-8. NULL is ignored.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`, and `utf8` be NULL or valid and NUL-terminated for the
/// length of the call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_text(app: *mut BerylClient, utf8: *const c_char) -> u32 {
    // SAFETY: the caller's promises, passed on.
    unsafe { text_change(app, utf8, TextChange::Replace) }
}

/// Characters typed, or committed by an input method, inserted at the caret of the field the
/// library edits in place, UTF-8. NULL is ignored.
///
/// # Safety
///
/// As for `beryl_client_text`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_text_insert(
    app: *mut BerylClient,
    utf8: *const c_char,
) -> u32 {
    // SAFETY: the caller's promises, passed on.
    unsafe { text_change(app, utf8, TextChange::Insert) }
}

/// The text an input method is composing, UTF-8, shown at the caret and not yet part of the
/// field's text. An empty string ends the composing. NULL is ignored.
///
/// # Safety
///
/// As for `beryl_client_text`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_text_preedit(
    app: *mut BerylClient,
    utf8: *const c_char,
) -> u32 {
    // SAFETY: the caller's promises, passed on.
    unsafe { text_change(app, utf8, TextChange::Preedit) }
}

/// The clipboard's text, UTF-8, the host's answer to `BERYL_REQUEST_PASTE`. NULL is ignored.
///
/// # Safety
///
/// As for `beryl_client_text`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_paste(app: *mut BerylClient, utf8: *const c_char) -> u32 {
    // SAFETY: the caller's promises.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            if let Some(text) = optional(utf8) {
                app.surface_host.paste(text);
            }
            BERYL_STATUS_OK
        })
    }
}

/// The operating system's preferred language as a BCP 47 language tag (such as `"fr-CA"` or
/// `"ja"`), UTF-8. May be called before or after the first surface; NULL is ignored.
///
/// # Safety
///
/// As for `beryl_client_text`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_language(app: *mut BerylClient, tag: *const c_char) -> u32 {
    // SAFETY: the caller's promises.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            if let Some(tag) = optional(tag) {
                app.surface_host.language(tag);
            }
            BERYL_STATUS_OK
        })
    }
}

/// Writes the next thing the client asks of the platform into `out` and returns true, or
/// returns false when there is none. The request's text stays valid until the next call of
/// this function or of `beryl_client_frame`.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`, and `out` point to a writable `BerylRequest`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_next_request(
    app: *mut BerylClient,
    out: *mut BerylRequest,
) -> bool {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, false, |app| {
            if out.is_null() {
                return false;
            }
            let Some(request) = app.next_request() else {
                return false;
            };
            // SAFETY: the host passes a writable request, as documented.
            out.write(request);
            true
        })
    }
}

/// The bytes this client hands to the next version of the library, which a host passes as the
/// next `BerylConfig`'s `handoff`: a JSON object in UTF-8, with no NUL at its end, of the screen,
/// the start screen's form, the focused element, the graphics tier and the music playing
/// (`NativeSurface::handoff`). Returns how many bytes there are, and writes them to `buffer`
/// only when `capacity` holds them all, so a host calls it with no buffer to learn the length.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`, and `buffer` be NULL or have `capacity` writable
/// bytes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_handoff(
    app: *mut BerylClient,
    buffer: *mut c_char,
    capacity: u32,
) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, 0, |app| {
            let bytes = app.surface_host.handoff().to_string().into_bytes();
            let Ok(length) = u32::try_from(bytes.len()) else {
                report("beryl_client_handoff: the handoff is larger than 4 GB");
                return 0;
            };
            if !buffer.is_null() && length <= capacity {
                // SAFETY: the host's buffer has `capacity` writable bytes, at least `length`.
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.cast::<u8>(), bytes.len());
            }
            length
        })
    }
}

/// Draws into an offscreen target of `width` by `height` pixels in place of a native surface,
/// for a host or test that has no view to give. `BERYL_STATUS_FAILED` when there is no GPU.
///
/// # Safety
///
/// `app` must come from `beryl_client_new`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_offscreen(
    app: *mut BerylClient,
    width: u32,
    height: u32,
) -> u32 {
    // SAFETY: `app` is the host's pointer from `beryl_client_new`, used on one thread.
    unsafe {
        with_client(app, BERYL_STATUS_FAILED, |app| {
            let drawn = app.surface_host.offscreen(width, height);
            if let Err(error) = &drawn {
                report(error);
            }
            status(drawn.is_ok())
        })
    }
}

/// Ends the app. Its frame log is finished and written, and the last settings it was asked to
/// save are on disk, before this returns. Even after a caught panic, every worker thread and
/// updater is stopped and joined and host wake callbacks are disabled before this returns.
///
/// # Safety
///
/// `app` must be NULL or come from `beryl_client_new`, and is not used again.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_close(app: *mut BerylClient) {
    shielded((), || {
        // SAFETY: `app` is the host's pointer from `beryl_client_new`, given up here.
        let Some(client) = (unsafe { app.as_mut() }) else {
            return;
        };
        client.shutdown_workers();
        // SAFETY: as above; nothing uses `app` after this, and every worker has already stopped.
        shielded((), || drop(unsafe { Box::from_raw(app) }));
    });
}
