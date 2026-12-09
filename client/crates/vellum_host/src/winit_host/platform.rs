//! The platform calls the desktop host makes around winit: the pointer's position during a
//! drag and each event's time stamp on macOS, and fullscreen.

use std::time::Instant;

use winit::event::WindowEvent;
use winit::window::Window;

use super::Running;

/// While a mouse button is held, tells the client where the pointer is now, as the system has
/// it (`Translator::sample_while_held`): before each frame, so the frame draws a dragged card
/// under the cursor, and on each move event, so a drag keeps frames coming. The move is stamped
/// with the time it was read.
pub(super) fn sample_pointer(running: &mut Running) {
    #[cfg(target_os = "macos")]
    if running.translator.held()
        && let Some(position) = crate::macos::pointer_now(&running.window)
        && let Some(input) = running.translator.sampled(position)
    {
        running.frames.handle_stamped(input, Some(Instant::now()));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = running;
}

/// When the operating system stamped the mouse or key event behind `event`, where the host can
/// learn it: on macOS, for a pointer move or button and for a key going down or up. The frame log
/// keeps it beside the time the client took the event.
pub(super) fn event_stamp(event: &WindowEvent) -> Option<Instant> {
    if !matches!(
        event,
        WindowEvent::CursorMoved { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::KeyboardInput { .. }
    ) {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos::event_stamp()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Makes `window` cover the whole display, or puts it back. On macOS this is winit's "simple"
/// fullscreen: the window grows over the display and hides the menu bar and the Dock, and the
/// window server composes it as it does any window. A fullscreen Space, which winit's
/// `Fullscreen::Borderless` makes on macOS, lets the system show the surface directly on a
/// `ProMotion` display, with a variable refresh: there the display link's own timestamps skipped
/// 12.5 ms or more about twice a second under load, so frames came late at every rate down to
/// 30 Hz, while the composed window held 120 Hz (docs/vellum-3d.md, "Measurements").
pub(super) fn set_fullscreen(window: &Window, on: bool) {
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.set_simple_fullscreen(on);
    }
    #[cfg(not(target_os = "macos"))]
    window.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
}

/// Whether `window` covers the whole display (`set_fullscreen`).
pub(super) fn is_fullscreen(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.simple_fullscreen()
    }
    #[cfg(not(target_os = "macos"))]
    window.fullscreen().is_some()
}
