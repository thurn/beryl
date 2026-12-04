//! The attributes the desktop host creates its window with: the title, the inner size and the
//! smallest size a person can resize the window to.

use winit::dpi::LogicalSize;
use winit::window::{Window, WindowAttributes};

use crate::WindowMode;

/// The narrowest inner width, in logical points, that a window a person opens can have. Below a
/// shorter side of 500 points the profile switches to the phone layout, so the desktop layout
/// has to hold down to this size. The smallest desktop window the interface checks cover
/// (`test_matrix.windows` in `data/client/profiles/desktop.json`) must not be below
/// `MIN_WIDTH` by `MIN_HEIGHT`, and a test reads these constants to check it.
pub const MIN_WIDTH: f64 = 1024.0;
/// The shortest inner height, in logical points, of a window a person opens (see `MIN_WIDTH`).
pub const MIN_HEIGHT: f64 = 640.0;

/// The attributes for a window of `size` logical points. A size smaller than the minimum in
/// either direction is one an agent asked for with `--size` (the tools open phone-sized
/// windows this way), so that window gets no minimum and is not clamped.
pub fn attributes(title: &str, size: (f64, f64), mode: WindowMode) -> WindowAttributes {
    let (width, height) = size;
    let mut attributes = Window::default_attributes()
        .with_title(title)
        .with_inner_size(LogicalSize::new(width, height));
    if width >= MIN_WIDTH && height >= MIN_HEIGHT {
        attributes = attributes.with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT));
    }
    if mode == WindowMode::Background {
        attributes = attributes.with_active(false);
    }
    attributes
}
