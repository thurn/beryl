//! The time the download queue reads, which tests replace so that no test sleeps.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(crate) trait Clock: Send + Sync {
    /// The time on a monotonic clock, for the delays between tries.
    fn now(&self) -> Instant;
    /// Seconds since the Unix epoch, for what is remembered across launches and for a
    /// `Retry-After` given as a date.
    fn unix(&self) -> u64;
}

/// The machine's clocks.
pub(crate) struct System;

impl Clock for System {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn unix(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }
}
