//! The refresh rate and scale of the display the desktop window is on, read again whenever the
//! window may have reached another display, so the frame pacing (`crate::rate`) counts frames
//! against the rate of the display that shows them. A change of scale reaches the client through
//! `Translator`, which turns winit's `ScaleFactorChanged` into a `Surface` input; this module
//! follows the rate.
//!
//! winit 0.30 sends no event when the window's display changes, or when the display's mode
//! changes. A window dragged to another display sends `Moved`, and one dragged to a display of
//! another scale also sends `ScaleFactorChanged`, so the display is read again on both.

use winit::event::WindowEvent;
use winit::window::Window;

use crate::frames::{FrameLoop, Ticks};

/// The rate where a display's is unknown, in frames a second.
const UNKNOWN_HZ: f32 = 60.0;

/// The display a window is on: its current refresh rate and its pixels per point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    /// The current mode's refresh rate, in frames a second.
    pub hz: f32,
    /// Physical pixels per logical point.
    pub scale: f64,
}

impl Display {
    /// The display `window` is on now. The rate is the current mode's, or the highest of the
    /// display's modes where the current one is unknown, or 60 where neither is known.
    #[must_use]
    pub fn read(window: &Window) -> Self {
        let millihertz = window.current_monitor().and_then(|monitor| {
            monitor.refresh_rate_millihertz().or_else(|| {
                monitor
                    .video_modes()
                    .map(|mode| mode.refresh_rate_millihertz())
                    .max()
            })
        });
        Self {
            hz: millihertz.map_or(UNKNOWN_HZ, |millihertz| millihertz as f32 / 1000.0),
            scale: window.scale_factor(),
        }
    }
}

/// Whether the refresh rate differs between `old` and `new`, so that the pacing must start again
/// for the new display. Rates within a hundredth of a frame a second are the same display mode
/// reported twice.
#[must_use]
pub fn changed(old: Display, new: Display) -> bool {
    (old.hz - new.hz).abs() > 0.01
}

/// Reads the refresh rate and scale of the display the window is on. The host's reader is the
/// window itself; a test gives its own.
pub trait ReadDisplay {
    /// The display the window is on now.
    fn read_display(&self) -> Display;
}

impl ReadDisplay for Window {
    fn read_display(&self) -> Display {
        Display::read(self)
    }
}

/// The display the window was last seen on, and what the host does when that changes.
#[derive(Clone, Copy, Debug)]
pub struct DisplayWatch {
    last: Display,
}

impl DisplayWatch {
    /// Watches a window that opened on `display`.
    #[must_use]
    pub fn new(display: Display) -> Self {
        Self { last: display }
    }

    /// The display the window was last seen on.
    #[must_use]
    pub fn display(&self) -> Display {
        self.last
    }

    /// After `event`, reads the display again if the event says the window may be on another
    /// display, and gives the frame loop the new display's rate if it differs from the last.
    pub fn follow<T: Ticks>(
        &mut self,
        event: &WindowEvent,
        reader: &impl ReadDisplay,
        frames: &mut FrameLoop<T>,
    ) {
        if !matches!(
            event,
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            return;
        }
        let display = reader.read_display();
        if changed(self.last, display) {
            frames.set_display_hz(display.hz);
        }
        self.last = display;
    }
}
