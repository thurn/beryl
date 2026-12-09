//! Keeping the window's size and the saved windowed size the same: the saved choice sets the
//! window's inner size (clamped to the display), and a size the player gives the window by
//! hand is saved as the current choice once they stop resizing.

use app_client::Input;
use app_client::settings::{Settings, WindowMode};
use kit_ui::input::Input as DeviceInput;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use super::platform::is_fullscreen;

/// How long the window's size must stay the same, in nanoseconds of the host's clock, before it
/// is saved. A drag of a window's edge sends a size for every frame of the drag.
pub(super) const SETTLE_NS: u64 = 500_000_000;

/// The inner size, in logical points, to give a window for the saved size `size` on a display
/// of `display` logical points: the saved size, cut down to the display in each direction.
pub(super) fn fit(size: (u32, u32), display: (f64, f64)) -> (f64, f64) {
    (
        f64::from(size.0).min(display.0),
        f64::from(size.1).min(display.1),
    )
}

/// The size of the display `window` is on, in logical points, or `None` when it is unknown.
fn display_of(monitor: Option<winit::monitor::MonitorHandle>) -> Option<(f64, f64)> {
    let monitor = monitor?;
    let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
    Some((size.width, size.height))
}

/// The inner size a window opening now gets for the saved size `size`.
pub(super) fn opening(event_loop: &ActiveEventLoop, size: (u32, u32)) -> (f64, f64) {
    display_of(event_loop.primary_monitor())
        .map_or((f64::from(size.0), f64::from(size.1)), |display| {
            fit(size, display)
        })
}

/// The size the window was last put in or left in, and a size the player is still dragging it to.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sizing {
    applied: (u32, u32),
    /// The newest size the window reported that is not `applied`, and when it did.
    pending: Option<((u32, u32), u64)>,
}

impl Sizing {
    /// For a window that opened `applied` logical points large.
    pub(super) fn new(applied: (f64, f64)) -> Self {
        Self {
            applied: rounded(applied),
            pending: None,
        }
    }

    /// The window reported `size` logical points at `now`. A size that is the one the host put
    /// it in is not the player's.
    pub(super) fn resized(&mut self, size: (f64, f64), now: u64) {
        let size = rounded(size);
        self.pending = (size != self.applied).then_some((size, now));
    }

    /// The size to save at `now`, once it has stood for `SETTLE_NS`. It is given once.
    pub(super) fn settled(&mut self, now: u64) -> Option<(u32, u32)> {
        let (size, since) = self.pending?;
        if now.saturating_sub(since) < SETTLE_NS {
            return None;
        }
        self.pending = None;
        self.applied = size;
        Some(size)
    }

    /// When `settled` will next give a size, if the player is resizing.
    pub(super) fn due(&self) -> Option<u64> {
        self.pending.map(|(_, since)| since + SETTLE_NS)
    }

    /// The host put the window in `size`, so that size is not the player's.
    pub(super) fn put(&mut self, size: (f64, f64)) {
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

/// Puts a windowed window in the size `settings` choose, when that differs from what it was
/// last put in. A full screen window keeps its size for when it leaves full screen.
pub(super) fn follow(window: &Window, sizing: &mut Sizing, settings: &Settings) {
    if settings.window_mode != WindowMode::Windowed || is_fullscreen(window) {
        return;
    }
    let chosen = settings.window_size.size();
    let Some(display) = display_of(window.current_monitor()) else {
        return;
    };
    let fitted = fit(chosen, display);
    if rounded(fitted) != sizing.applied {
        let _ = window.request_inner_size(LogicalSize::new(fitted.0, fitted.1));
        sizing.put(fitted);
    }
}

/// The client's input for a size the player settled on.
pub(super) fn told(size: (u32, u32)) -> Input {
    Input::Device(DeviceInput::WindowSize {
        width: size.0,
        height: size.1,
    })
}

#[cfg(test)]
mod tests {
    use super::{SETTLE_NS, Sizing, fit};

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
