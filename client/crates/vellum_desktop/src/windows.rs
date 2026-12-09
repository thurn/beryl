//! The Windows calls the host makes that winit does not: the window's `HWND` and `HINSTANCE`,
//! which `vellum_client_surface_window` takes, and opening a web link with `ShellExecuteW`. A
//! link is never passed to `cmd /C start`, which would read `&` and `^` in it as commands.
#![expect(unsafe_code, reason = "the Win32 call that opens a link")]

use std::ffi::c_void;

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// The window's `HWND` and `HINSTANCE`, or `None` where winit gives no Win32 handle.
pub fn handles(window: &Window) -> Option<(*mut c_void, *mut c_void)> {
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let hinstance = handle.hinstance.map_or(0, std::num::NonZeroIsize::get);
    Some((handle.hwnd.get() as *mut c_void, hinstance as *mut c_void))
}

/// Opens `url`, which the caller checked is an `http` or `https` link, in the default browser,
/// on a thread of its own so that no frame waits for it.
pub fn open_url(url: &str) {
    let wide: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    std::thread::spawn(move || {
        let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        // SAFETY: both strings are NUL-terminated UTF-16 that live for the call, and the other
        // arguments are NULL, which ShellExecuteW allows.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns a value above 32 when it succeeds.
        if (result as isize) <= 32 {
            eprintln!("the link could not be opened: error {}", result as isize);
        }
    });
}
