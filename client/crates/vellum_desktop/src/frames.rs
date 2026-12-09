//! When the host asks the library for a frame. After each `vellum_client_frame` the library
//! says when it wants the next one (`VellumWake`): now, at a time, or never. The host keeps its
//! ticks running, pauses them, or pauses them until a timer, as the iOS host's `schedule` does
//! (`client/crates/vellum_client/ios/Vellum/Table.swift`). Every input, and every wake call from
//! the library, starts the ticks again.

use std::time::{Duration, Instant};

use crate::ffi::{VELLUM_WAKE_AT, VELLUM_WAKE_NEVER, VellumWake};

/// What to do with the ticks after a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Keep ticking.
    Run,
    /// Stop until an input or a wake.
    Pause,
    /// Stop until the monotonic time in nanoseconds, or an input or a wake before it.
    PauseUntil(u64),
}

/// The plan for `wake`, returned by a frame at `now` while ticking at `hz`. A time within the
/// next tick keeps the ticks running, since a timer could not wake them sooner.
pub fn plan(wake: VellumWake, now: u64, hz: f32) -> Plan {
    match wake.kind {
        VELLUM_WAKE_NEVER => Plan::Pause,
        VELLUM_WAKE_AT => {
            let interval = (1e9 / f64::from(hz.max(1.0))) as u64;
            if wake.at > now.saturating_add(interval) {
                Plan::PauseUntil(wake.at)
            } else {
                Plan::Run
            }
        }
        // `VELLUM_WAKE_NOW`, and a kind this host does not know.
        _ => Plan::Run,
    }
}

/// The monotonic clock the host gives the library, in nanoseconds: `CACurrentMediaTime` on
/// macOS, the clock the display link's timestamps use, and the time since the host started
/// elsewhere. It converts a time back to an `Instant` for the event loop's timers.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    origin: Instant,
    origin_ns: u64,
}

impl Clock {
    pub fn start() -> Self {
        let mut clock = Self {
            origin: Instant::now(),
            origin_ns: 0,
        };
        clock.origin_ns = clock.now();
        clock
    }

    /// The time now, in nanoseconds.
    #[cfg_attr(
        target_os = "macos",
        expect(clippy::unused_self, reason = "elsewhere it is used")
    )]
    pub fn now(&self) -> u64 {
        #[cfg(target_os = "macos")]
        {
            (objc2_quartz_core::CACurrentMediaTime() * 1e9) as u64
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.origin_ns + self.origin.elapsed().as_nanos() as u64
        }
    }

    /// The `Instant` at the clock's time `at`.
    pub fn instant(&self, at: u64) -> Instant {
        self.origin + Duration::from_nanos(at.saturating_sub(self.origin_ns))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::VELLUM_WAKE_NOW;

    fn wake(kind: u32, at: u64) -> VellumWake {
        VellumWake { kind, at, hz: 60.0 }
    }

    #[test]
    fn a_wake_becomes_a_plan() {
        let now = 1_000_000_000;
        let tick = 1_000_000_000 / 60;
        assert_eq!(plan(wake(VELLUM_WAKE_NOW, 0), now, 60.0), Plan::Run);
        assert_eq!(plan(wake(VELLUM_WAKE_NEVER, 0), now, 60.0), Plan::Pause);
        assert_eq!(
            plan(wake(VELLUM_WAKE_AT, now + tick / 2), now, 60.0),
            Plan::Run
        );
        assert_eq!(
            plan(wake(VELLUM_WAKE_AT, now + 2 * tick), now, 60.0),
            Plan::PauseUntil(now + 2 * tick)
        );
        assert_eq!(plan(wake(VELLUM_WAKE_AT, now - 5), now, 60.0), Plan::Run);
        assert_eq!(plan(wake(99, 0), now, 60.0), Plan::Run);
        // A rate of zero is taken as one frame a second, not a division by zero.
        assert_eq!(
            plan(wake(VELLUM_WAKE_AT, now + 2 * tick), now, 0.0),
            Plan::Run
        );
    }

    #[test]
    fn the_clock_turns_its_times_into_instants() {
        let clock = Clock::start();
        let now = clock.now();
        let later = clock.instant(now + 1_000_000);
        assert!(later >= clock.origin + Duration::from_millis(1));
        assert_eq!(clock.instant(0), clock.origin);
    }
}
