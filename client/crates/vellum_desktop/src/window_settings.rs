//! Keeping the window's size and the saved windowed size the same: the saved choice sets the
//! window's inner size (clamped to the display), and a size the player gives the window by
//! hand is saved as the current choice once they stop resizing.

use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

use crate::ffi::VellumWindowSettings;

const MIN_SIZE: (f64, f64) = (1024.0, 640.0);
const DEFAULT_SIZE: (u32, u32) = (1600, 900);

/// The window size before its first surface is attached.
pub fn initial_size(
    event_loop: &ActiveEventLoop,
    settings: Option<VellumWindowSettings>,
) -> (f64, f64) {
    let size = settings.map_or(DEFAULT_SIZE, |settings| (settings.width, settings.height));
    opening(event_loop, size)
}

pub fn attributes(size: (f64, f64)) -> WindowAttributes {
    Window::default_attributes()
        .with_title("Vellum")
        .with_inner_size(LogicalSize::new(size.0, size.1))
        .with_min_inner_size(LogicalSize::new(MIN_SIZE.0, MIN_SIZE.1))
}

/// How long the window's size must stay the same, in nanoseconds of the host's clock, before it
/// is saved. A drag of a window's edge sends a size for every frame of the drag.
pub(crate) const SETTLE_NS: u64 = 500_000_000;

/// The inner size, in logical points, to give a window for the saved size `size` on a display
/// of `display` logical points: the saved size, cut down to the display in each direction.
pub(crate) fn fit(size: (u32, u32), display: (f64, f64)) -> (f64, f64) {
    (
        f64::from(size.0).min(display.0).max(MIN_SIZE.0),
        f64::from(size.1).min(display.1).max(MIN_SIZE.1),
    )
}

/// The size of the display `window` is on, in logical points, or `None` when it is unknown.
fn display_of(monitor: Option<winit::monitor::MonitorHandle>) -> Option<(f64, f64)> {
    let monitor = monitor?;
    let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
    Some((size.width, size.height))
}

/// The inner size a window opening now gets for the saved size `size`.
pub(crate) fn opening(event_loop: &ActiveEventLoop, size: (u32, u32)) -> (f64, f64) {
    fit(
        size,
        display_of(event_loop.primary_monitor()).unwrap_or((f64::INFINITY, f64::INFINITY)),
    )
}

/// The size the window was last put in or left in, and a size the player is still dragging it to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sizing {
    applied: (u32, u32),
    /// The newest size the window reported that is not `applied`, and when it did.
    pending: Option<((u32, u32), u64)>,
}

impl Sizing {
    /// For a window that opened `applied` logical points large.
    pub(crate) fn new(applied: (f64, f64)) -> Self {
        Self {
            applied: rounded(applied),
            pending: None,
        }
    }

    /// The window reported `size` logical points at `now`. A size that is the one the host put
    /// it in is not the player's.
    pub(crate) fn resized(&mut self, size: (f64, f64), now: u64) {
        let size = rounded(size);
        self.pending = (size != self.applied).then_some((size, now));
    }

    /// The size to save at `now`, once it has stood for `SETTLE_NS`. It is given once.
    pub(crate) fn settled(&mut self, now: u64) -> Option<(u32, u32)> {
        let (size, since) = self.pending?;
        if now.saturating_sub(since) < SETTLE_NS {
            return None;
        }
        self.pending = None;
        self.applied = size;
        Some(size)
    }

    /// When `settled` will next give a size, if the player is resizing.
    pub(crate) fn due(&self) -> Option<u64> {
        self.pending.map(|(_, since)| since + SETTLE_NS)
    }

    /// The host put the window in `size`, so that size is not the player's.
    pub(crate) fn put(&mut self, size: (f64, f64)) {
        self.applied = rounded(size);
        self.pending = None;
    }
}

fn rounded(size: (f64, f64)) -> (u32, u32) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a window's size in points is a small positive number"
    )]
    (size.0.round() as u32, size.1.round() as u32)
}

/// Last settings applied to this window, and the size a hand resize will save.
pub struct Settings {
    applied: Option<VellumWindowSettings>,
    sizing: Sizing,
}

impl Settings {
    pub fn new(applied: Option<VellumWindowSettings>, size: (f64, f64)) -> Self {
        Self {
            applied,
            sizing: Sizing::new(size),
        }
    }

    /// Applies only a changed setting. Unrelated settings and display moves must not reset
    /// the player's window size.
    pub fn follow(&mut self, window: &Window, desired: VellumWindowSettings) {
        let previous = self.applied.replace(desired);
        if previous.is_some_and(|settings| settings == desired) {
            return;
        }
        let mode_changed =
            previous.is_none_or(|settings| settings.fullscreen != desired.fullscreen);
        if mode_changed {
            self.sizing.pending = None;
            set_fullscreen(window, desired.fullscreen);
        }
        if !desired.fullscreen {
            let chosen = (desired.width, desired.height);
            let size = fit(
                chosen,
                display_of(window.current_monitor()).unwrap_or((f64::INFINITY, f64::INFINITY)),
            );
            if mode_changed || rounded(size) != self.sizing.applied {
                self.sizing.put(size);
                let _ = window.request_inner_size(LogicalSize::new(size.0, size.1));
            }
        }
    }

    pub fn toggle(&mut self, window: &Window) -> bool {
        let fullscreen = !is_fullscreen(window);
        self.sizing.pending = None;
        set_fullscreen(window, fullscreen);
        if let Some(applied) = &mut self.applied {
            applied.fullscreen = is_fullscreen(window);
        }
        is_fullscreen(window)
    }

    pub fn resized(&mut self, window: &Window, size: PhysicalSize<u32>, now: u64) {
        if self.applied.is_some_and(|settings| !settings.fullscreen)
            && !is_fullscreen(window)
            && !window.is_maximized()
        {
            let size = size.to_logical::<f64>(window.scale_factor());
            if size.width >= MIN_SIZE.0 && size.height >= MIN_SIZE.1 {
                self.sizing.resized((size.width, size.height), now);
            }
        }
    }

    pub fn due(&self) -> Option<u64> {
        self.sizing.due()
    }

    pub fn settled(&mut self, now: u64) -> Option<(u32, u32)> {
        let size = self.sizing.settled(now)?;
        if let Some(applied) = &mut self.applied {
            (applied.width, applied.height) = size;
        }
        Some(size)
    }
}

/// On macOS, simple fullscreen preserves the composed window's refresh cadence.
pub fn set_fullscreen(window: &Window, on: bool) {
    if is_fullscreen(window) == on {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.set_simple_fullscreen(on);
    }
    #[cfg(not(target_os = "macos"))]
    window.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
}

pub fn is_fullscreen(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowExtMacOS;
        window.simple_fullscreen()
    }
    #[cfg(not(target_os = "macos"))]
    window.fullscreen().is_some()
}

#[cfg(test)]
mod tests {
    use super::{SETTLE_NS, Sizing, fit};
    use winit::dpi::LogicalSize;

    #[test]
    fn an_opened_window_has_the_minimum_size() {
        let attributes = super::attributes((1280.0, 720.0));
        assert_eq!(
            attributes.inner_size,
            Some(LogicalSize::new(1280.0, 720.0).into())
        );
        assert_eq!(
            attributes.min_inner_size,
            Some(LogicalSize::new(1024.0, 640.0).into())
        );
    }

    #[test]
    fn a_1080p_choice_is_cut_down_to_a_1600x900_display() {
        assert_eq!(fit((1920, 1080), (1600.0, 900.0)), (1600.0, 900.0));
        assert_eq!(fit((1280, 720), (1600.0, 900.0)), (1280.0, 720.0));
    }

    #[test]
    fn a_resized_window_is_saved_once_after_it_stops() {
        let mut sizing = Sizing::new((1280.0, 720.0));
        sizing.resized((1300.0, 740.0), 0);
        sizing.resized((1350.0, 760.0), 100_000_000);
        assert_eq!(sizing.due(), Some(100_000_000 + SETTLE_NS));
        assert_eq!(sizing.settled(SETTLE_NS), None, "still resizing");
        let later = 100_000_000 + SETTLE_NS;
        assert_eq!(sizing.settled(later), Some((1350, 760)));
        assert_eq!(sizing.settled(later + SETTLE_NS), None, "given once");
    }

    #[test]
    fn the_size_the_host_chose_is_not_saved() {
        let mut sizing = Sizing::new((1600.0, 900.0));
        sizing.put((1280.0, 720.0));
        sizing.resized((1280.0, 720.0), 0);
        assert_eq!(sizing.settled(10 * SETTLE_NS), None);
    }
}
