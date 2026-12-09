//! The Linux window handles that `vellum_client_surface_window` takes, which winit gives as raw
//! handles: an X11 window's XID and `Display *`, or a Wayland window's `wl_surface *` and
//! `wl_display *`.

use std::ffi::c_void;

use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;

use crate::ffi::{VELLUM_WINDOW_WAYLAND, VELLUM_WINDOW_XLIB};

/// The window's kind (`VELLUM_WINDOW_XLIB` or `VELLUM_WINDOW_WAYLAND`) and its two handles, or
/// `None` where winit gives neither an X11 nor a Wayland window.
pub fn handles(window: &Window) -> Option<(u32, (*mut c_void, *mut c_void))> {
    let display = window.display_handle().ok()?.as_raw();
    match (window.window_handle().ok()?.as_raw(), display) {
        (RawWindowHandle::Xlib(handle), RawDisplayHandle::Xlib(display)) => {
            // The C interface passes the XID in a pointer's bits.
            let xid = std::ptr::without_provenance_mut(handle.window as usize);
            let display = display
                .display
                .map_or(std::ptr::null_mut(), std::ptr::NonNull::as_ptr);
            Some((VELLUM_WINDOW_XLIB, (xid, display)))
        }
        (RawWindowHandle::Wayland(handle), RawDisplayHandle::Wayland(display)) => Some((
            VELLUM_WINDOW_WAYLAND,
            (handle.surface.as_ptr(), display.display.as_ptr()),
        )),
        _ => None,
    }
}
