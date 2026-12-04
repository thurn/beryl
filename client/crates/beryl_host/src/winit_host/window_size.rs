//! Keeping the window's size and the saved window size the same. A saved size sets the
//! window's inner size at start and when the choice changes, and a size the player gives the
//! window by hand is reported to the client once the resizing has stopped, so that it is saved
//! as the current size choice.

use app_client::Input;
use app_client::settings::{Settings, WindowMode, WindowSize};
use kit_ui::input::Input as DeviceInput;
use winit::dpi::LogicalSize;
use winit::window::Window;

/// How long the window's size must stay the same before it counts as the size the player
/// chose by hand, in nanoseconds of the host's clock.
pub(super) const QUIET_NS: u64 = 400_000_000;

/// The inner size, in logical points, the window should have for `size` when the window mode
/// is `mode` and the display is `display` points across, or `None` when the window is not
/// windowed. A size larger than the display is cut down to it, one side at a time.
pub(super) fn target(
    mode: WindowMode,
    size: WindowSize,
    display: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    if mode != WindowMode::Windowed {
        return None;
    }
    let (width, height) = size.size();
    let (width, height) = (f64::from(width), f64::from(height));
    Some(match display {
        Some((across, down)) => (width.min(across), height.min(down)),
        None => (width, height),
    })
}

/// Waits for a hand resize to stop. Each size noted restarts the wait, and the size is handed
/// out once, when no other size has come for `QUIET_NS`.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Settle {
    pending: Option<(u64, (u32, u32))>,
}

impl Settle {
    /// The window had `size` at `now`.
    pub(super) fn note(&mut self, now: u64, size: (u32, u32)) {
        self.pending = Some((now, size));
    }

    /// Whether a size is waiting to settle.
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// When the waiting size settles, if one is waiting.
    pub(super) fn deadline(&self) -> Option<u64> {
        self.pending.map(|(at, _)| at + QUIET_NS)
    }

    /// The size that has stayed the same since `QUIET_NS` before `now`. It is handed out once.
    pub(super) fn settled(&mut self, now: u64) -> Option<(u32, u32)> {
        let (at, size) = self.pending?;
        if now < at + QUIET_NS {
            return None;
        }
        self.pending = None;
        Some(size)
    }
}

/// What the host remembers of the window's size.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sizing {
    /// The window mode and size the window was last put in, or `None` before the first.
    applied: Option<(WindowMode, WindowSize)>,
    /// The size a request made, which the `Resized` event it causes is not a hand resize of.
    expected: Option<(u32, u32)>,
    settle: Settle,
}

/// The window's inner size in logical points, rounded.
fn logical(window: &Window) -> (u32, u32) {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    (size.width.round() as u32, size.height.round() as u32)
}

/// The size of the window's display in logical points, when the system says it.
fn display(window: &Window) -> Option<(f64, f64)> {
    let monitor = window.current_monitor()?;
    let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
    (size.width > 0.0 && size.height > 0.0).then_some((size.width, size.height))
}

impl Sizing {
    /// The sizing of a window just opened at the size the saved settings choose: the window is
    /// cut down to the display when the display is smaller.
    pub(super) fn opened(window: &Window) -> Self {
        let mut sizing = Self::default();
        let size = logical(window);
        let fits = |(width, height): (u32, u32), (across, down): (f64, f64)| {
            f64::from(width) <= across && f64::from(height) <= down
        };
        if let Some(display) = display(window).filter(|&display| !fits(size, display)) {
            let (width, height) = (
                f64::from(size.0).min(display.0),
                f64::from(size.1).min(display.1),
            );
            sizing.expected = Some((width.round() as u32, height.round() as u32));
            let _ = window.request_inner_size(LogicalSize::new(width, height));
        }
        sizing
    }

    /// Puts the window at the size `settings` choose, when they choose a window and it is not
    /// that size yet and the player is not in the middle of resizing it.
    pub(super) fn follow(&mut self, window: &Window, settings: &Settings) {
        let chosen = (settings.window_mode, settings.window_size);
        if self.applied == Some(chosen) || self.settle.waiting() {
            return;
        }
        self.applied = Some(chosen);
        let Some((width, height)) = target(chosen.0, chosen.1, display(window)) else {
            return;
        };
        let wanted = (width.round() as u32, height.round() as u32);
        if wanted == logical(window) {
            return;
        }
        self.expected = Some(wanted);
        // The size is taken from the window's own size afterwards, so a window manager that
        // refuses the request is not an error here.
        let _ = window.request_inner_size(LogicalSize::new(width, height));
    }

    /// The window was resized, by a request of the host or by the player.
    pub(super) fn resized(&mut self, window: &Window, fullscreen: bool, now: u64) {
        let size = logical(window);
        if self.expected == Some(size) {
            self.expected = None;
            return;
        }
        if !fullscreen {
            self.settle.note(now, size);
        }
    }

    /// The input that tells the client the player's resizing has stopped, once it has.
    pub(super) fn settled(&mut self, now: u64) -> Option<Input> {
        let (width, height) = self.settle.settled(now)?;
        // The setting now matches the window, so `follow` has nothing to carry out.
        self.applied = Some((WindowMode::Windowed, WindowSize::of(width, height)));
        Some(Input::Device(DeviceInput::WindowSized(width, height)))
    }

    /// When the host must next look at `settled`, in nanoseconds of its clock.
    pub(super) fn deadline(&self) -> Option<u64> {
        self.settle.deadline()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Option<(f64, f64)> = Some((1600.0, 900.0));

    #[test]
    fn a_size_larger_than_the_display_is_clamped_to_it() {
        assert_eq!(
            target(WindowMode::Windowed, WindowSize::Hd1080, DISPLAY),
            Some((1600.0, 900.0))
        );
    }

    #[test]
    fn a_size_that_fits_is_kept() {
        assert_eq!(
            target(WindowMode::Windowed, WindowSize::Hd720, DISPLAY),
            Some((1280.0, 720.0))
        );
        assert_eq!(
            target(WindowMode::Windowed, WindowSize::Hd1080, None),
            Some((1920.0, 1080.0))
        );
    }

    #[test]
    fn a_wide_display_clamps_only_the_side_that_is_too_large() {
        assert_eq!(
            target(
                WindowMode::Windowed,
                WindowSize::Hd1080,
                Some((3000.0, 800.0))
            ),
            Some((1920.0, 800.0))
        );
    }

    #[test]
    fn full_screen_sets_no_size() {
        assert_eq!(
            target(WindowMode::Fullscreen, WindowSize::Hd720, DISPLAY),
            None
        );
    }

    #[test]
    fn a_resized_window_is_stored_once_after_it_stops() {
        let mut settle = Settle::default();
        settle.note(0, (1000, 600));
        assert_eq!(settle.settled(QUIET_NS - 1), None);
        // A later size restarts the wait.
        settle.note(QUIET_NS - 1, (1100, 650));
        assert_eq!(settle.settled(QUIET_NS), None);
        assert_eq!(settle.deadline(), Some(2 * QUIET_NS - 1));
        assert_eq!(settle.settled(2 * QUIET_NS - 1), Some((1100, 650)));
        assert_eq!(settle.settled(10 * QUIET_NS), None);
        assert!(!settle.waiting());
    }
}
