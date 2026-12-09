//! The uploader's clock, which tests replace with one they move by hand.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Time as the uploader sees it.
pub trait Clock: Send + Sync {
    /// Time since an arbitrary start, which never goes backwards.
    fn now(&self) -> Duration;
    /// Milliseconds since the Unix epoch, which name spool items.
    fn unix_ms(&self) -> u64;
    /// How long to wait in real time for a wake-up before looking at the clock again, when the
    /// next thing is due at `until` on this clock.
    fn real_wait(&self, until: Duration) -> Duration;
}

/// The system's clock.
#[derive(Debug)]
pub struct SystemClock {
    started: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn unix_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    fn real_wait(&self, until: Duration) -> Duration {
        until.saturating_sub(self.now())
    }
}

/// A clock that moves only when [`FakeClock::advance`] moves it.
#[derive(Debug, Default)]
pub struct FakeClock {
    nanos: AtomicU64,
}

impl FakeClock {
    /// The Unix time at the fake clock's zero: 2026-01-01T00:00:00Z.
    const EPOCH_MS: u64 = 1_767_225_600_000;

    /// Moves the clock forward.
    pub fn advance(&self, by: Duration) {
        let nanos = u64::try_from(by.as_nanos()).unwrap_or(u64::MAX);
        self.nanos.fetch_add(nanos, Ordering::AcqRel);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        Duration::from_nanos(self.nanos.load(Ordering::Acquire))
    }

    fn unix_ms(&self) -> u64 {
        Self::EPOCH_MS + u64::try_from(self.now().as_millis()).unwrap_or(0)
    }

    /// Looks again every millisecond, since nothing tells the uploader the clock moved.
    fn real_wait(&self, _: Duration) -> Duration {
        Duration::from_millis(1)
    }
}

/// The UTC timestamp for an event in a `PostHog` batch.
pub(crate) fn timestamp(unix_ms: u64) -> String {
    let day = crate::state::day(unix_ms);
    let seconds = unix_ms / 1000 % 86_400;
    let hours = seconds / 3600;
    let minutes = seconds / 60 % 60;
    let seconds = seconds % 60;
    let millis = unix_ms % 1000;
    format!("{day}T{hours:02}:{minutes:02}:{seconds:02}.{millis:03}Z")
}
