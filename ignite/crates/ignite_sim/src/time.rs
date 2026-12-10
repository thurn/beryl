//! Simulated time. [`SimTime`] is whole milliseconds since the Unix epoch, in UTC, so a moment in
//! a run and a moment in the snapshot compare directly. Nothing in the simulator reads the
//! system clock.

use std::fmt;
use std::ops::{Add, Sub};

use ignite_core::time::{TimeError, Timestamp};
use serde::{Deserialize, Serialize};

/// A moment in a run: milliseconds since the Unix epoch, in UTC.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct SimTime(pub u64);

/// A span of simulated time, in milliseconds.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Span(pub u64);

impl Span {
    pub const ZERO: Span = Span(0);

    pub const fn millis(ms: u64) -> Self {
        Span(ms)
    }

    pub const fn seconds(s: u64) -> Self {
        Span(s * 1000)
    }

    pub const fn minutes(m: u64) -> Self {
        Span(m * 60_000)
    }

    pub const fn hours(h: u64) -> Self {
        Span(h * 3_600_000)
    }

    /// A span of `s` seconds, rounded to the millisecond; negative or non-finite is zero.
    pub fn from_secs_f64(s: f64) -> Self {
        if s.is_finite() && s > 0.0 {
            Span((s * 1000.0).round() as u64)
        } else {
            Span::ZERO
        }
    }

    pub fn as_secs_f64(self) -> f64 {
        self.0 as f64 / 1000.0
    }
}

impl SimTime {
    pub fn from_timestamp(t: Timestamp) -> Self {
        SimTime(t.millis().max(0) as u64)
    }

    pub fn timestamp(self) -> Timestamp {
        Timestamp::from_millis(self.0 as i64)
    }

    /// Parses RFC 3339 with `Z` or a numeric offset (`2026-12-03T00:00:00-08:00`), as scenarios
    /// write their window.
    pub fn parse(text: &str) -> Result<Self, TimeError> {
        let error = || TimeError(text.to_owned());
        if text.ends_with('Z') {
            return Timestamp::parse(text).map(Self::from_timestamp);
        }
        if text.len() < 6 {
            return Err(error());
        }
        let (body, offset) = text.split_at(text.len() - 6);
        let bytes = offset.as_bytes();
        let sign = match bytes[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return Err(error()),
        };
        if bytes[3] != b':' {
            return Err(error());
        }
        let hours: i64 = offset[1..3].parse().map_err(|_| error())?;
        let minutes: i64 = offset[4..6].parse().map_err(|_| error())?;
        let local = Timestamp::parse(&format!("{body}Z"))?;
        let utc = local.millis() - sign * (hours * 3600 + minutes * 60) * 1000;
        Ok(SimTime(utc.max(0) as u64))
    }

    /// Seconds from `earlier` to this moment, or zero if `earlier` is later.
    pub fn secs_since(self, earlier: SimTime) -> f64 {
        self.0.saturating_sub(earlier.0) as f64 / 1000.0
    }

    /// This moment in Pacific time, as `YYYY-MM-DD HH:MM PT`, for reports.
    pub fn pt(self) -> String {
        let utc = self.timestamp();
        let offset_hours = if pacific_daylight(utc) { 7 } else { 8 };
        let local = utc
            .plus_seconds(-f64::from(offset_hours) * 3600.0)
            .to_string();
        // `Timestamp` prints `YYYY-MM-DDTHH:MM:SS.fffZ`.
        format!("{} {} PT", &local[..10], &local[11..16])
    }
}

/// Whether US daylight time is in force in Pacific time at `utc`: from 02:00 PST on the second
/// Sunday of March to 02:00 PDT on the first Sunday of November.
fn pacific_daylight(utc: Timestamp) -> bool {
    let year: i64 = utc.day()[..4].parse().unwrap_or(1970);
    let sunday_on_or_after = |month: u32, day: u32| -> i64 {
        let date = format!("{year:04}-{month:02}-{day:02}T00:00:00Z");
        let days = Timestamp::parse(&date).map_or(0, Timestamp::days);
        // 1970-01-01 was a Thursday; `(days + 4) % 7` is 0 on a Sunday.
        days + (7 - (days + 4).rem_euclid(7)) % 7
    };
    let start = sunday_on_or_after(3, 8) * 86_400_000 + 10 * 3_600_000; // 02:00 PST = 10:00 UTC
    let end = sunday_on_or_after(11, 1) * 86_400_000 + 9 * 3_600_000; // 02:00 PDT = 09:00 UTC
    (start..end).contains(&utc.millis())
}

impl Add<Span> for SimTime {
    type Output = SimTime;
    fn add(self, rhs: Span) -> SimTime {
        SimTime(self.0.saturating_add(rhs.0))
    }
}

impl Sub<SimTime> for SimTime {
    type Output = Span;
    fn sub(self, rhs: SimTime) -> Span {
        Span(self.0.saturating_sub(rhs.0))
    }
}

impl fmt::Display for SimTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.timestamp())
    }
}
