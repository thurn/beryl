//! A desktop host's window, attached through `beryl_client_surface_window` as a host that loads
//! the library would. On macOS the host passes a `CAMetalLayer` it made, never its view. On
//! Windows a window's swap chain must be gone before the next library loaded into the process
//! makes one on the same window, so closing one client and starting another on that window
//! must work. The module is built only on Apple silicon and Windows (`main.rs`).

use std::ffi::{CString, c_void};

use beryl_client::ffi::{
    BERYL_MODE_COMPUTER, BERYL_STATUS_OK, BerylClient, BerylConfig, BerylInsets,
    beryl_client_close, beryl_client_frame, beryl_client_new, beryl_client_status,
    beryl_client_surface_lost, beryl_client_surface_window,
};

/// The time of the `tick`th sixtieth of a second, in nanoseconds.
const fn tick(tick: u64) -> u64 {
    tick * 16_666_667
}

/// A client in computer mode replaying the recording `verbs-zones` from a folder of its own.
#[allow(unsafe_code)]
fn computer_client(name: &str) -> *mut BerylClient {
    let dir = std::env::temp_dir().join(format!("beryl-client-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder is made");
    beryl_client::fixture::write("verbs-zones", &dir.join("verbs-zones.json"))
        .expect("the recording writes");
    let path = CString::new(dir.to_string_lossy().as_bytes()).expect("no NUL in the path");
    let config = BerylConfig {
        size: u32::try_from(size_of::<BerylConfig>()).expect("the config is small"),
        fixture: c"verbs-zones".as_ptr(),
        data_dir: path.as_ptr(),
        stand_in: std::ptr::null(),
        stand_in_deck: std::ptr::null(),
        stand_in_opponent: std::ptr::null(),
        stand_in_seed: 0,
        display_hz: 60.0,
        wake: None,
        context: std::ptr::null_mut(),
        mode: BERYL_MODE_COMPUTER,
        version_dir: std::ptr::null(),
        handoff: std::ptr::null(),
        handoff_len: 0,
        wake_generation: 0,
        channel: std::ptr::null(),
    };
    // SAFETY: the config's strings live for the call.
    let app = unsafe { beryl_client_new(&raw const config) };
    assert!(!app.is_null(), "the computer client starts");
    app
}

/// Attaches the window `kind` with `handle` and `handle2` to `app` at 800 by 600 pixels and
/// draws two frames from `first`, asserting that each call succeeds.
///
/// # Safety
///
/// `app` comes from `beryl_client_new`, and the handles name a live layer or window of `kind`
/// that outlives its surface.
#[allow(unsafe_code)]
unsafe fn attach_and_draw(
    app: *mut BerylClient,
    kind: u32,
    handle: *mut c_void,
    handle2: *mut c_void,
    first: u64,
) {
    let insets = BerylInsets {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };
    // SAFETY: the caller's promise, passed on.
    unsafe {
        assert_eq!(
            beryl_client_surface_window(app, kind, handle, handle2, 800, 600, 1.0, insets),
            BERYL_STATUS_OK,
            "the window attaches"
        );
        beryl_client_frame(app, tick(first));
        beryl_client_frame(app, tick(first + 1));
        assert_eq!(beryl_client_status(app), BERYL_STATUS_OK, "the frames draw");
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
#[allow(unsafe_code)]
fn a_metal_layer_attaches_draws_and_attaches_again_after_it_is_lost() {
    use beryl_client::ffi::BERYL_WINDOW_APPKIT_VIEW;
    use objc2_quartz_core::CAMetalLayer;

    let layer = CAMetalLayer::new();
    let handle: *mut c_void = std::ptr::from_ref::<CAMetalLayer>(&layer).cast_mut().cast();
    let app = computer_client("surface-window-metal");
    // SAFETY: `app` is used on this thread only, and the layer outlives it.
    unsafe {
        attach_and_draw(
            app,
            BERYL_WINDOW_APPKIT_VIEW,
            handle,
            std::ptr::null_mut(),
            0,
        );
        assert_eq!(beryl_client_surface_lost(app), BERYL_STATUS_OK);
        attach_and_draw(
            app,
            BERYL_WINDOW_APPKIT_VIEW,
            handle,
            std::ptr::null_mut(),
            10,
        );
        // With the surface attached, the same call takes a new size.
        let insets = BerylInsets {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        };
        assert_eq!(
            beryl_client_surface_window(
                app,
                BERYL_WINDOW_APPKIT_VIEW,
                handle,
                std::ptr::null_mut(),
                1024,
                768,
                2.0,
                insets
            ),
            BERYL_STATUS_OK,
            "the attached surface resizes"
        );
        beryl_client_frame(app, tick(20));
        assert_eq!(beryl_client_status(app), BERYL_STATUS_OK);
        beryl_client_close(app);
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

    let class_name: Vec<u16> = "BerylSurfaceWindowTest\0".encode_utf16().collect();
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
        if window.is_null() && beryl_net::under_wine() {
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
    use beryl_client::ffi::BERYL_WINDOW_WIN32;
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

    let Some((window, instance)) = hidden_window() else {
        return;
    };
    let first = computer_client("surface-window-win32-first");
    // SAFETY: each client is used on this thread only, and the window outlives both.
    unsafe {
        attach_and_draw(first, BERYL_WINDOW_WIN32, window, instance, 0);
        assert_eq!(beryl_client_surface_lost(first), BERYL_STATUS_OK);
        beryl_client_close(first);
        let second = computer_client("surface-window-win32-second");
        attach_and_draw(second, BERYL_WINDOW_WIN32, window, instance, 0);
        beryl_client_close(second);
        DestroyWindow(window);
    }
}
