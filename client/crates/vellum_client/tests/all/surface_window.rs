//! A desktop host's window, attached through `vellum_client_surface_window` as a host that loads
//! the library would. On macOS the host passes a `CAMetalLayer` it made, never its view. On
//! Windows a window's swap chain must be gone before the next library loaded into the process
//! makes one on the same window, so closing one client and starting another on that window
//! must work. The module is built only on Apple silicon and Windows (`main.rs`).

use std::ffi::{CString, c_void};

use vellum_client::ffi::{
    VELLUM_MODE_COMPUTER, VELLUM_STATUS_OK, VellumClient, VellumConfig, VellumInsets,
    vellum_client_close, vellum_client_frame, vellum_client_new, vellum_client_status,
    vellum_client_surface_lost, vellum_client_surface_window,
};

/// The time of the `tick`th sixtieth of a second, in nanoseconds.
const fn tick(tick: u64) -> u64 {
    tick * 16_666_667
}

/// A client in computer mode replaying the recording `verbs-zones` from a folder of its own.
#[allow(unsafe_code)]
fn computer_client(name: &str) -> *mut VellumClient {
    let dir = std::env::temp_dir().join(format!("vellum-client-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder is made");
    vellum_client::fixture::write("verbs-zones", &dir.join("verbs-zones.json"))
        .expect("the recording writes");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let config = VellumConfig {
        size: u32::try_from(size_of::<VellumConfig>()).expect("the config is small"),
        fixture: c"verbs-zones".as_ptr(),
        data_dir: path.as_ptr(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 60.0,
        wake: None,
        context: std::ptr::null_mut(),
        mode: VELLUM_MODE_COMPUTER,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: 0,
        channel: std::ptr::null(),
        host_commit: std::ptr::null(),
        host_interface: 0,
        launch_wait_ms: 0,
        host_ms: 0,
    };
    // SAFETY: the config's strings live for the call.
    let app = unsafe { vellum_client_new(&raw const config) };
    assert!(!app.is_null(), "the computer client starts");
    app
}

/// Attaches the window `kind` with `handle` and `handle2` to `app` at 800 by 600 pixels and
/// draws two frames from `first`, asserting that each call succeeds.
///
/// # Safety
///
/// `app` comes from `vellum_client_new`, and the handles name a live layer or window of `kind`
/// that outlives its surface.
#[allow(unsafe_code)]
unsafe fn attach_and_draw(
    app: *mut VellumClient,
    kind: u32,
    handle: *mut c_void,
    handle2: *mut c_void,
    first: u64,
) {
    let insets = VellumInsets {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };
    // SAFETY: the caller's promise, passed on.
    unsafe {
        assert_eq!(
            vellum_client_surface_window(app, kind, handle, handle2, 800, 600, 1.0, insets),
            VELLUM_STATUS_OK,
            "the window attaches"
        );
        vellum_client_frame(app, tick(first));
        vellum_client_frame(app, tick(first + 1));
        assert_eq!(
            vellum_client_status(app),
            VELLUM_STATUS_OK,
            "the frames draw"
        );
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[allow(unsafe_code)]
fn a_metal_layer_attaches_draws_and_attaches_again_after_it_is_lost() {
    use objc2_quartz_core::CAMetalLayer;
    use vellum_client::ffi::VELLUM_WINDOW_APPKIT_VIEW;

    let layer = CAMetalLayer::new();
    let handle: *mut c_void = std::ptr::from_ref::<CAMetalLayer>(&layer).cast_mut().cast();
    let app = computer_client("surface-window-metal");
    // SAFETY: `app` is used on this thread only, and the layer outlives it.
    unsafe {
        attach_and_draw(
            app,
            VELLUM_WINDOW_APPKIT_VIEW,
            handle,
            std::ptr::null_mut(),
            0,
        );
        assert_eq!(vellum_client_surface_lost(app), VELLUM_STATUS_OK);
        attach_and_draw(
            app,
            VELLUM_WINDOW_APPKIT_VIEW,
            handle,
            std::ptr::null_mut(),
            10,
        );
        // With the surface attached, the same call takes a new size.
        let insets = VellumInsets {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        };
        assert_eq!(
            vellum_client_surface_window(
                app,
                VELLUM_WINDOW_APPKIT_VIEW,
                handle,
                std::ptr::null_mut(),
                1024,
                768,
                2.0,
                insets
            ),
            VELLUM_STATUS_OK,
            "the attached surface resizes"
        );
        vellum_client_frame(app, tick(20));
        assert_eq!(vellum_client_status(app), VELLUM_STATUS_OK);
        vellum_client_close(app);
    }
}

/// A hidden window of a class this test registers, and the module that made it.
#[cfg(windows)]
#[allow(unsafe_code)]
fn hidden_window() -> Option<(*mut c_void, *mut c_void)> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    let class_name: Vec<u16> = "VellumSurfaceWindowTest\0".encode_utf16().collect();
    // SAFETY: plain Win32 calls with a NUL-terminated class name that outlives them; the class
    // has the system's default window procedure.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        assert!(!instance.is_null(), "the test has a module handle");
        let mut class: WNDCLASSW = std::mem::zeroed();
        class.lpfnWndProc = Some(DefWindowProcW);
        class.hInstance = instance;
        class.lpszClassName = class_name.as_ptr();
        assert_ne!(RegisterClassW(&raw const class), 0, "the class registers");
        let window = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            800,
            600,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if window.is_null() && vellum_net::under_wine() {
            println!(
                "skipping the presentation test: Wine could not create a Win32 window (CreateWindowExW)"
            );
            return None;
        }
        assert!(!window.is_null(), "the window is made");
        Some((window, instance))
    }
}

#[cfg(windows)]
#[test]
#[allow(unsafe_code)]
fn a_second_client_draws_in_a_window_after_the_first_closed() {
    use vellum_client::ffi::VELLUM_WINDOW_WIN32;
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

    let Some((window, instance)) = hidden_window() else {
        return;
    };
    let first = computer_client("surface-window-win32-first");
    // SAFETY: each client is used on this thread only, and the window outlives both.
    unsafe {
        attach_and_draw(first, VELLUM_WINDOW_WIN32, window, instance, 0);
        assert_eq!(vellum_client_surface_lost(first), VELLUM_STATUS_OK);
        vellum_client_close(first);
        let second = computer_client("surface-window-win32-second");
        attach_and_draw(second, VELLUM_WINDOW_WIN32, window, instance, 0);
        vellum_client_close(second);
        DestroyWindow(window);
    }
}
