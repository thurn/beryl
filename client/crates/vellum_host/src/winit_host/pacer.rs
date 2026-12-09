//! Frame pacing for the desktop winit host: a macOS display link where available, or winit's
//! redraw requests paced to the rate the frame loop asks for (`set_rate`).

use std::sync::Arc;

use winit::window::Window;

use crate::frames::Ticks;

/// What `RedrawPacer::due` says the event loop should do at `now`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Due {
    /// No frame is wanted, so the pacer needs neither a redraw nor a wakeup timer.
    Idle,
    /// A tick is due now: request a redraw immediately.
    Now,
    /// The next tick is due at this timestamp, in nanoseconds since the host started.
    At(u64),
}

/// Paces winit redraw requests to the rate chosen by the frame loop, using the host's own
/// nanosecond clock with no sleeping.
#[derive(Clone, Copy, Debug)]
pub(super) struct RedrawPacer {
    running: bool,
    interval_ns: u64,
    last_tick: Option<u64>,
}

impl RedrawPacer {
    /// Starts a redraw pacer at `hz` frames a second, initially idle.
    #[must_use]
    pub(super) fn new(hz: f32) -> Self {
        Self {
            running: false,
            interval_ns: interval_ns(hz),
            last_tick: None,
        }
    }

    /// Starts pacing ticks while `running` is true and stops otherwise.
    pub(super) fn set_running(&mut self, running: bool) {
        self.running = running;
    }

    /// Sets the target rate in frames a second. Takes effect at the next tick.
    pub(super) fn set_rate(&mut self, hz: f32) {
        self.interval_ns = interval_ns(hz);
    }

    /// Records that a tick ran at `now` (nanoseconds since the host started).
    pub(super) fn record_tick(&mut self, now: u64) {
        self.last_tick = Some(now);
    }

    /// Returns whether a redraw should be requested now, waited on until a future timestamp, or
    /// left idle, given the host clock `now` in nanoseconds.
    #[must_use]
    pub(super) fn due(&self, now: u64) -> Due {
        if !self.running {
            return Due::Idle;
        }
        match self.last_tick {
            None => Due::Now,
            Some(last) => {
                let next = last.saturating_add(self.interval_ns);
                if now >= next { Due::Now } else { Due::At(next) }
            }
        }
    }
}

/// The nanosecond interval between ticks at `hz` frames a second.
fn interval_ns(hz: f32) -> u64 {
    let hz = if hz.is_finite() && hz >= 1.0 { hz } else { 1.0 };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "1e9 / hz for hz >= 1.0 is positive and at most 1e9, which fits in u64"
    )]
    {
        (1e9 / f64::from(hz)).round() as u64
    }
}

/// Where ticks come from on the desktop winit host.
pub(super) enum Pacer {
    /// A macOS display link: its ticks arrive as `UserEvent::Tick`.
    #[cfg(target_os = "macos")]
    Link(crate::macos::DisplayLink),
    /// winit's redraw requests, paced to `set_rate` via `ControlFlow::WaitUntil`.
    Redraw {
        window: Arc<Window>,
        pacer: RedrawPacer,
    },
}

impl Pacer {
    /// A redraw-request pacer for `window`, starting at `display_hz`.
    pub(super) fn redraw(window: Arc<Window>, display_hz: f32) -> Self {
        Self::Redraw {
            window,
            pacer: RedrawPacer::new(display_hz),
        }
    }

    /// Whether this pacer drives ticks through `WindowEvent::RedrawRequested`.
    pub(super) fn is_redraw(&self) -> bool {
        matches!(self, Self::Redraw { .. })
    }

    /// Records that a tick ran at `now`, in nanoseconds since the host started.
    pub(super) fn record_tick(&mut self, now: u64) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Link(_) => {}
            Self::Redraw { pacer, .. } => pacer.record_tick(now),
        }
    }

    /// In `about_to_wait`, requests a redraw if a tick is due at `now`, or returns the
    /// nanosecond timestamp the event loop should wait until. Returns `None` when idle or
    /// driven by a display link.
    pub(super) fn wait_or_redraw(&self, now: u64) -> Option<u64> {
        match self {
            #[cfg(target_os = "macos")]
            Self::Link(_) => None,
            Self::Redraw { window, pacer } => match pacer.due(now) {
                Due::Idle => None,
                Due::Now => {
                    window.request_redraw();
                    None
                }
                Due::At(at) => Some(at),
            },
        }
    }
}

impl Ticks for Pacer {
    fn set_running(&mut self, running: bool) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Link(link) => link.set_running(running),
            Self::Redraw { pacer, .. } => pacer.set_running(running),
        }
    }

    fn set_rate(&mut self, hz: f32) {
        match self {
            #[cfg(target_os = "macos")]
            Self::Link(link) => link.set_rate(hz),
            Self::Redraw { pacer, .. } => pacer.set_rate(hz),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Due, RedrawPacer};

    const NS_30_HZ: u64 = 33_333_333;
    const NS_60_HZ: u64 = 16_666_667;

    #[test]
    fn ticks_fall_one_interval_apart() {
        let mut pacer = RedrawPacer::new(60.0);
        assert_eq!(pacer.due(0), Due::Idle);

        pacer.set_running(true);
        assert_eq!(pacer.due(0), Due::Now);
        pacer.record_tick(1_000_000);

        let expected = 1_000_000 + NS_60_HZ;
        assert_eq!(pacer.due(2_000_000), Due::At(expected));
        assert_eq!(pacer.due(expected - 1), Due::At(expected));
        assert_eq!(pacer.due(expected), Due::Now);

        pacer.record_tick(expected);
        assert_eq!(pacer.due(expected + 100), Due::At(expected + NS_60_HZ));
        assert_eq!(pacer.due(expected + NS_60_HZ), Due::Now);
    }

    #[test]
    fn late_tick_does_not_cause_a_burst() {
        let mut pacer = RedrawPacer::new(30.0);
        pacer.set_running(true);
        pacer.record_tick(0);

        // Six intervals pass without a tick.
        let late = 200_000_000;
        assert_eq!(pacer.due(late), Due::Now);
        pacer.record_tick(late);

        // The next tick is a full interval after the late tick, not immediate catch-up.
        assert_eq!(pacer.due(late + 1), Due::At(late + NS_30_HZ));
        assert_eq!(pacer.due(late + NS_30_HZ - 1), Due::At(late + NS_30_HZ));
        assert_eq!(pacer.due(late + NS_30_HZ), Due::Now);
    }

    #[test]
    fn rate_change_applies_at_next_tick() {
        let mut pacer = RedrawPacer::new(60.0);
        pacer.set_running(true);
        pacer.record_tick(100_000_000);
        assert_eq!(pacer.due(105_000_000), Due::At(100_000_000 + NS_60_HZ));

        // Lowering to 30 Hz pushes the next tick out immediately.
        pacer.set_rate(30.0);
        assert_eq!(pacer.due(105_000_000), Due::At(100_000_000 + NS_30_HZ));
        assert_eq!(pacer.due(120_000_000), Due::At(100_000_000 + NS_30_HZ));

        // Raising back to 60 Hz while already past the 60 Hz deadline makes it due at once.
        pacer.set_rate(60.0);
        assert_eq!(pacer.due(120_000_000), Due::Now);
    }

    #[test]
    fn idle_pacer_waits_and_respects_interval_on_resume() {
        let mut pacer = RedrawPacer::new(30.0);
        pacer.set_running(true);
        pacer.record_tick(10_000_000);

        pacer.set_running(false);
        assert_eq!(pacer.due(15_000_000), Due::Idle);
        assert_eq!(pacer.due(100_000_000), Due::Idle);

        // Resuming within the interval still paces the next frame.
        pacer.set_running(true);
        assert_eq!(pacer.due(15_000_000), Due::At(10_000_000 + NS_30_HZ));
        // Resuming after the interval is due immediately.
        assert_eq!(pacer.due(100_000_000), Due::Now);
    }

    #[test]
    fn non_positive_or_non_finite_rates_clamp_safely() {
        for bad in [0.0, -30.0, f32::NAN, f32::INFINITY] {
            let mut pacer = RedrawPacer::new(bad);
            pacer.set_running(true);
            pacer.record_tick(0);
            assert_eq!(pacer.due(1), Due::At(1_000_000_000));
        }
    }
}
