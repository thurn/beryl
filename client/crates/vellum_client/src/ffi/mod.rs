//! The C functions the iOS and Android hosts call (docs/vellum-3d.md, "Hosts"), declared for Swift in
//! `include/vellum_client.h` and wrapped for Kotlin by `android`'s JNI functions. A `VellumClient` is the
//! whole app, including the client, its feed and the native surface host. Each function is
//! called on the platform's main thread, which owns the view and the display's ticks. Only the
//! wake callback the host gives `vellum_client_new` is called from other threads.
//!
//! `new` starts a client and `exports` holds every other function. Every function catches a
//! panic, so that none unwinds into the host: a panic in a call with a client fails that client
//! (`with_client`), and every later call with it does nothing.
//!
//! These are the only items in the crate allowed `unsafe`: each trusts a pointer the host
//! passes, and says which and why.

#[cfg(target_os = "android")]
mod android;
mod exports;
mod new;
mod request_kinds;
mod services;
mod types;

use std::ffi::{CStr, CString, c_char};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use vellum_host::NativeSurface;

pub use exports::*;
#[cfg(target_os = "android")]
use new::{Start, start_client};
pub use new::{vellum_client_new, vellum_client_new_with_language};
pub use request_kinds::*;
pub use services::*;
pub use types::*;

/// The app's error log, `vellum.log` in its data folder: an Android app's standard error goes
/// nowhere, so errors and panics are written here too, for `just client android-smoke` to read.
static ERRORS: OnceLock<PathBuf> = OnceLock::new();

/// Prints `message` and adds it to the error log without panicking.
fn report(message: &str) {
    shielded((), || {
        let _ = writeln!(std::io::stderr(), "vellum: {message}");
        let Some(path) = ERRORS.get() else {
            return;
        };
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{message}");
        }
    });
}

/// Writes the warnings and errors of the libraries that report through the `log` crate (wgpu
/// among them) to `wgpu.log` in the app's data folder: a phone shows no standard error.
struct LibraryLog(PathBuf);

impl log::Log for LibraryLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)
        {
            let _ = writeln!(
                file,
                "{} {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

/// Sends errors and panics to the error log in `data_dir`, and libraries' warnings to
/// `wgpu.log` beside it, once. It runs before the live feed starts telemetry, so the crash
/// reporter's panic hook runs first and then calls these (`app::telemetry`).
fn log_errors_in(data_dir: &Path) {
    crate::app::telemetry::process_started();
    if ERRORS.set(data_dir.join("vellum.log")).is_ok() {
        let logger = Box::new(LibraryLog(data_dir.join("wgpu.log")));
        if log::set_boxed_logger(logger).is_ok() {
            log::set_max_level(log::LevelFilter::Warn);
        }
        vellum_session::journal::install_panic_hook();
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            report(&format!("panic: {info}"));
            default(info);
        }));
    }
}

/// The app, as the hosts hold it: an opaque pointer.
pub struct VellumClient {
    surface_host: NativeSurface,
    /// Whether this client was started for a desktop host (`VELLUM_MODE_COMPUTER`), which handles
    /// desktop-only requests such as `VELLUM_REQUEST_RELOAD`.
    computer: bool,
    /// The text of the last request `vellum_client_next_request` returned, which its struct points
    /// into until the next call.
    request_text: CString,
    /// The interface version the host reports, which says which request kinds it carries out.
    host_interface: u32,
    /// Whether a call panicked. Every later call does nothing and returns its failure value,
    /// since the client's state may be half changed.
    failed: bool,
    /// Gates the host's wake callback: cleared when the client fails or closes so no worker can
    /// invoke the host callback afterwards.
    wake_enabled: Arc<AtomicBool>,
    /// The updater, which a desktop host's live app runs when this build has an update host
    /// and key. Dropping the client stops its thread and waits for it.
    updater: Option<vellum_update::Updater>,
    locale_assets: Option<crate::updates::LocaleAssets>,
    /// Whether the next call with this client panics, for the test of `with_client`.
    #[cfg(feature = "tools")]
    panic_next: bool,
    /// Whether the last request `nextRequest` returned to the Kotlin host had a text.
    #[cfg(target_os = "android")]
    request_has_text: bool,
    /// The Android window the host's surface gave, held until the surface is lost.
    #[cfg(target_os = "android")]
    window: Option<android::Window>,
}

impl VellumClient {
    /// Disables host wake callbacks and stops and joins every worker thread and subsystem,
    /// isolating each step in its own panic guard so a failure in one cannot leave other workers
    /// running after close.
    pub(super) fn shutdown_workers(&mut self) {
        self.wake_enabled.store(false, Ordering::Release);
        shielded((), || drop(self.updater.take()));
        shielded((), || drop(self.locale_assets.take()));
        shielded((), || self.surface_host.shutdown_workers());
        #[cfg(target_os = "android")]
        shielded((), || drop(self.window.take()));
    }
}

/// Drops a caught panic payload inside a second `catch_unwind`, leaking a nested panic payload
/// rather than letting a panicking `Drop` unwind across an `extern "C"` boundary.
fn drop_panic_payload(payload: Box<dyn std::any::Any + Send>) {
    if let Err(nested) = catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        std::mem::forget(nested);
    }
}

/// Runs `body`, or returns `fallback` if it panics, for a function that takes no client.
fn shielded<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(payload) => {
            drop_panic_payload(payload);
            fallback
        }
    }
}

/// Runs `body` with the client `app` and returns what it returns. Returns `fallback` without
/// running it when `app` is NULL or has failed. A panic in `body` fails the client, disables
/// host wakes, is written to the error log, and returns `fallback`.
///
/// # Safety
///
/// `app` must be NULL or come from `vellum_client_new`, not yet closed, and be used on one thread.
///
/// The call is marked as running for the freeze watchdog (`vellum_telemetry::hang`) until it
/// returns, under the caller's file and line.
#[allow(unsafe_code)]
#[track_caller]
unsafe fn with_client<T>(
    app: *mut VellumClient,
    fallback: T,
    body: impl FnOnce(&mut VellumClient) -> T,
) -> T {
    // SAFETY: the caller's promise.
    let Some(client) = (unsafe { app.as_mut() }) else {
        return fallback;
    };
    if client.failed {
        return fallback;
    }
    let _running = vellum_telemetry::hang::enter(std::panic::Location::caller());
    let caught = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(feature = "tools")]
        assert!(
            !std::mem::take(&mut client.panic_next),
            "a test asked this call to panic"
        );
        body(client)
    }));
    match caught {
        Ok(value) => value,
        Err(payload) => {
            client.failed = true;
            client.wake_enabled.store(false, Ordering::Release);
            drop_panic_payload(payload);
            report("a call into the library panicked, and its client does nothing from now on");
            fallback
        }
    }
}

/// Makes the next call with `app` panic inside its guard, for the test that a panic fails the
/// client instead of unwinding into the host.
///
/// # Safety
///
/// `app` must come from `vellum_client_new` and not be closed.
#[cfg(feature = "tools")]
#[allow(unsafe_code)]
pub unsafe fn panic_on_next_call(app: *mut VellumClient) {
    // SAFETY: the caller's promise.
    if let Some(client) = unsafe { app.as_mut() } {
        client.panic_next = true;
    }
}

/// What the text field named `name` holds, or `None` when `app` is NULL or has failed, for the
/// tests that type into a field through the C functions.
///
/// # Safety
///
/// `app` must be NULL or come from `vellum_client_new`, not yet closed.
#[cfg(feature = "tools")]
#[allow(unsafe_code)]
pub unsafe fn field(app: *mut VellumClient, name: &str) -> Option<kit_ui::widgets::FieldState> {
    // SAFETY: the caller's promise, passed on.
    unsafe { with_client(app, None, |client| Some(client.surface_host.field(name))) }
}

/// Whether the last frame the client of `app` drew has an element named `name`, for a test that
/// waits for a screen before pressing on it. `false` when `app` is NULL or has failed.
///
/// # Safety
///
/// `app` must be NULL or come from `vellum_client_new`, not yet closed.
#[cfg(feature = "tools")]
#[allow(unsafe_code)]
pub unsafe fn shows(app: *mut VellumClient, name: &str) -> bool {
    // SAFETY: the caller's promise, passed on.
    unsafe {
        with_client(app, false, |client| {
            let frame = client.surface_host.client().last_frame();
            (frame.resolved.iter()).any(|element| frame.name(element.name) == name)
        })
    }
}

/// Whether the last frame follows reduced motion, for tests of host inputs.
///
/// # Safety
///
/// `app` must be NULL or come from `vellum_client_new`, not yet closed.
#[cfg(feature = "tools")]
#[allow(unsafe_code)]
pub unsafe fn reduced_motion(app: *mut VellumClient) -> bool {
    // SAFETY: the caller's promise, passed on.
    unsafe {
        with_client(app, false, |client| {
            client.surface_host.client().last_frame().reduced_motion()
        })
    }
}

/// The output and raster dimensions in physical pixels, for headless checks.
///
/// # Safety
///
/// `app` must be NULL or come from `vellum_client_new`, not yet closed.
#[cfg(feature = "tools")]
#[allow(unsafe_code)]
pub unsafe fn render_dimensions(app: *mut VellumClient) -> Option<([u32; 2], [u32; 2])> {
    // SAFETY: the caller's promise, passed on.
    unsafe { with_client(app, None, |client| client.surface_host.render_dimensions()) }
}

/// Sends `input` to the client of `app`, which takes it at the next frame, for a test of an
/// input that no C function carries yet, such as a desktop window entering full screen. Does
/// nothing when `app` is NULL or has failed.
///
/// # Safety
///
/// `app` must be NULL or come from `vellum_client_new`, not yet closed.
#[cfg(feature = "tools")]
#[allow(unsafe_code)]
pub unsafe fn send_input(app: *mut VellumClient, input: app_client::Input) {
    // SAFETY: the caller's promise, passed on.
    unsafe { with_client(app, (), |client| client.surface_host.send(input)) }
}

/// A C string as Rust's, or `None` for NULL.
///
/// # Safety
///
/// `string` must be NULL or valid and NUL-terminated for the length of the call.
#[allow(unsafe_code)]
unsafe fn optional(string: *const c_char) -> Option<String> {
    // SAFETY: the caller's promise.
    (!string.is_null()).then(|| {
        unsafe { CStr::from_ptr(string) }
            .to_string_lossy()
            .into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PanickingPayload;

    impl Drop for PanickingPayload {
        fn drop(&mut self) {
            std::panic::panic_any(NestedPanickingPayload);
        }
    }

    struct NestedPanickingPayload;

    impl Drop for NestedPanickingPayload {
        fn drop(&mut self) {
            panic!("nested payload drop panicked");
        }
    }

    #[test]
    fn shielded_contains_panicking_payload_drop() {
        let value = shielded(VELLUM_STATUS_FAILED, || -> u32 {
            std::panic::panic_any(PanickingPayload);
        });
        assert_eq!(value, VELLUM_STATUS_FAILED);
    }
}
