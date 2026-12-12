//! A machine's planned shutdown: `ignite shutdown --in 5m` or `ignite shutdown --at "mon 7pm"`.
//!
//! A person who is about to reboot a machine (into another operating system, say) would
//! otherwise lose every worker's turn and running command on it, and the machine's tickets would
//! wait, held, until it came back. A planned shutdown hands the work over instead:
//!
//! 1. [`DRAIN_S`] before the deadline the machine is set `off`, so it takes no new ticket, tip
//!    round or idle job. A deadline nearer than that drains the machine at once.
//! 2. [`WRAP_UP_S`] before the deadline its daemon tells each session that holds a ticket on it
//!    to land or release before the deadline.
//! 3. At the deadline the daemon stops each session still holding a ticket there, as
//!    `ignite pool stop` does: the work is saved and the ticket is open for other machines. Once
//!    the machine holds nothing, the daemon posts a notification that it is ready to reboot.
//! 4. The first heartbeat after the machine booted again ends the shutdown and restores the
//!    state the machine had before the drain. A machine that is still up [`NO_REBOOT_S`] after
//!    the deadline, without having rebooted, gets its state back the same way, so that a
//!    reboot that never happened does not keep the machine off.
//!
//! The hub keeps the shutdown in the machine's fleet setting, so every machine and the
//! dashboard see it, and its upkeep and the heartbeat route carry out steps 1 and 4.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::fleet::{FleetSettings, MachineState};
use crate::time::{Timestamp, civil_from_days, days_from_civil};

/// How long before the deadline the machine stops taking new work: about as long as a typical
/// ticket takes, so that most tickets it starts can still land before it goes down.
pub const DRAIN_S: f64 = 3600.0;

/// How long before the deadline the sessions on the machine are told to wrap up.
pub const WRAP_UP_S: f64 = 900.0;

/// How long after the deadline a machine that did not reboot keeps its shutdown.
pub const NO_REBOOT_S: f64 = 7200.0;

/// A planned shutdown of one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shutdown {
    /// When the machine goes down.
    pub at: Timestamp,
    /// When the shutdown was asked for. A boot before it is not the reboot the shutdown waits
    /// for.
    pub requested: Timestamp,
    /// The state the machine had when the drain set it `off`, which it gets back when the
    /// shutdown ends. `None` until the drain begins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<MachineState>,
}

/// Why a shutdown ended by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The machine booted after the drain began.
    Rebooted,
    /// The machine is still up [`NO_REBOOT_S`] after the deadline and did not reboot.
    NoReboot,
}

impl Shutdown {
    pub fn new(at: Timestamp, requested: Timestamp) -> Self {
        Self {
            at,
            requested,
            resume: None,
        }
    }

    /// When the machine stops taking new work.
    pub fn drain_from(self) -> Timestamp {
        self.at.plus_seconds(-DRAIN_S).max(self.requested)
    }

    /// When the sessions on the machine are told to wrap up.
    pub fn wrap_up_from(self) -> Timestamp {
        self.at.plus_seconds(-WRAP_UP_S).max(self.requested)
    }

    /// Whether a heartbeat at `now` from a machine that booted at `booted_at` ends the shutdown.
    /// A machine that booted after the drain began has rebooted. A daemon that cannot read its
    /// boot time sends none, and its shutdown ends only once the deadline is long past.
    pub fn ended(self, booted_at: Option<Timestamp>, now: Timestamp) -> Option<Ended> {
        if booted_at.is_some_and(|booted| booted > self.drain_from()) {
            Some(Ended::Rebooted)
        } else if now.seconds_since(self.at) >= NO_REBOOT_S {
            Some(Ended::NoReboot)
        } else {
            None
        }
    }

    /// The plan, one line, with times in the local time `offset_minutes` east of UTC.
    pub fn describe(self, now: Timestamp, offset_minutes: i32) -> String {
        let when = |time: Timestamp| local_text(time, offset_minutes);
        let mut text = format!("shuts down at {}", when(self.at));
        if now < self.drain_from() {
            let _ = write!(text, "; takes no new work from {}", when(self.drain_from()));
        } else {
            text.push_str("; takes no new work");
        }
        if now < self.wrap_up_from() {
            let _ = write!(
                text,
                ", tells its sessions to wrap up at {}",
                when(self.wrap_up_from())
            );
        }
        if now < self.at {
            text.push_str(", and stops the sessions still holding tickets at the deadline");
        } else {
            text.push_str("; the deadline has passed, so its sessions are stopped");
        }
        text
    }
}

impl FleetSettings {
    /// Sets `off` each machine whose shutdown's drain has begun by `now`, remembering the state
    /// it had, and returns their names.
    pub fn drain_shutdowns(&mut self, now: Timestamp) -> Vec<String> {
        let mut drained = Vec::new();
        for (name, setting) in &mut self.machines {
            let Some(shutdown) = setting.shutdown.as_mut() else {
                continue;
            };
            if now < shutdown.drain_from() || setting.state == MachineState::Off {
                continue;
            }
            shutdown.resume.get_or_insert(setting.state);
            setting.state = MachineState::Off;
            setting.state_until = None;
            drained.push(name.clone());
        }
        drained
    }

    /// Removes `name`'s shutdown and gives the machine back the state it had before the drain.
    /// Returns whether it had one.
    pub fn end_shutdown(&mut self, name: &str) -> bool {
        let Some(setting) = self.machines.get_mut(name) else {
            return false;
        };
        let Some(shutdown) = setting.shutdown.take() else {
            return false;
        };
        if let Some(resume) = shutdown.resume {
            setting.state = resume;
        }
        true
    }
}

/// Adds a change of shutdown to a line of the fleet's change log.
pub fn describe_change(before: Option<Shutdown>, after: Option<Shutdown>, change: &mut String) {
    match (before, after) {
        (Some(old), Some(new)) if old.at == new.at => {}
        (_, Some(new)) => {
            let _ = write!(change, ", shuts down at {}", new.at);
        }
        (Some(_), None) => change.push_str(", shutdown ended"),
        (None, None) => {}
    }
}

/// Parses `--in`: a whole number of seconds, minutes or hours, or several of them together, as
/// in `90s`, `5m`, `2h` or `1h30m`.
pub fn parse_duration(text: &str) -> Result<f64, String> {
    let error = || format!("{text:?} is not a duration such as 5m, 2h or 1h30m");
    let mut total = 0.0;
    let mut digits = String::new();
    for c in text.trim().chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let unit = match c.to_ascii_lowercase() {
            's' => 1.0,
            'm' => 60.0,
            'h' => 3600.0,
            'd' => 86_400.0,
            _ => return Err(error()),
        };
        let count: f64 = digits.parse().map_err(|_| error())?;
        total += count * unit;
        digits.clear();
    }
    if !digits.is_empty() || total <= 0.0 {
        return Err(error());
    }
    Ok(total)
}

const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MILLIS_PER_MINUTE: i64 = 60_000;
const MINUTES_PER_DAY: i64 = 1440;

/// Parses `--at`, a moment after `now` in the local time `offset_minutes` east of UTC:
/// RFC 3339 in UTC, `YYYY-MM-DD HH:MM`, or a time of day with an optional day before it, as in
/// `7pm`, `19:00`, `today 7pm`, `tomorrow 9:30am` or `monday 7pm`. A time of day alone is the
/// next time the clock shows it, and a weekday is the next such day, a week ahead if the time
/// has passed today. The offset is the one in force now, so a moment across a change to or from
/// daylight time is an hour out.
pub fn parse_moment(text: &str, now: Timestamp, offset_minutes: i32) -> Result<Timestamp, String> {
    if let Ok(time) = Timestamp::parse(text) {
        return Ok(time);
    }
    let error = || {
        format!(
            "{text:?} is not a time such as \"7pm\", \"monday 7pm\", \"tomorrow 9:30am\" or \
             \"2026-12-14 19:00\""
        )
    };
    let offset = i64::from(offset_minutes);
    let local_minutes = now.millis().div_euclid(MILLIS_PER_MINUTE) + offset;
    let today = local_minutes.div_euclid(MINUTES_PER_DAY);
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let (day, clock) = match words.as_slice() {
        [clock] => (None, clock.as_str()),
        [day, clock] => (Some(day.as_str()), clock.as_str()),
        _ => return Err(error()),
    };
    let minute_of_day = parse_clock(clock).ok_or_else(error)?;
    let date = match day {
        None => {
            let passed = minute_of_day <= local_minutes.rem_euclid(MINUTES_PER_DAY);
            today + i64::from(passed)
        }
        Some("today") => today,
        Some("tomorrow") => today + 1,
        Some(day) => {
            if let Some(date) = parse_date(day) {
                date
            } else {
                let weekday = WEEKDAYS
                    .iter()
                    .position(|name| day.len() >= 3 && name.starts_with(&day[..3]))
                    .ok_or_else(error)?;
                let ahead = (weekday as i64 - weekday_of(today)).rem_euclid(7);
                let passed =
                    ahead == 0 && minute_of_day <= local_minutes.rem_euclid(MINUTES_PER_DAY);
                today + if passed { 7 } else { ahead }
            }
        }
    };
    let moment = Timestamp::from_millis(
        (date * MINUTES_PER_DAY + minute_of_day - offset) * MILLIS_PER_MINUTE,
    );
    if moment <= now {
        return Err(format!("{text:?} has already passed"));
    }
    Ok(moment)
}

/// Minutes after midnight of `7pm`, `7:30pm`, `19:00` or `7`.
fn parse_clock(text: &str) -> Option<i64> {
    let (body, half) = if let Some(body) = text.strip_suffix("am") {
        (body, Some(0))
    } else if let Some(body) = text.strip_suffix("pm") {
        (body, Some(12))
    } else {
        (text, None)
    };
    let (hour, minute) = body.split_once(':').unwrap_or((body, "0"));
    let (hour, minute): (i64, i64) = (hour.parse().ok()?, minute.parse().ok()?);
    if minute > 59 {
        return None;
    }
    let hour = match half {
        Some(add) if (1..=12).contains(&hour) => hour % 12 + add,
        None if hour <= 23 => hour,
        _ => return None,
    };
    Some(hour * 60 + minute)
}

/// Days since the epoch of `YYYY-MM-DD`.
fn parse_date(text: &str) -> Option<i64> {
    let mut parts = text.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// 0 for Sunday. The epoch was a Thursday.
fn weekday_of(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// `time` in the local time `offset_minutes` east of UTC, as `Mon Dec 14 7:00 PM`.
pub fn local_text(time: Timestamp, offset_minutes: i32) -> String {
    let minutes = time.millis().div_euclid(MILLIS_PER_MINUTE) + i64::from(offset_minutes);
    let days = minutes.div_euclid(MINUTES_PER_DAY);
    let (_, month, day) = civil_from_days(days);
    let minute_of_day = minutes.rem_euclid(MINUTES_PER_DAY);
    let (hour, minute) = (minute_of_day / 60, minute_of_day % 60);
    let weekday = WEEKDAYS[weekday_of(days) as usize];
    let weekday = format!("{}{}", weekday[..1].to_uppercase(), &weekday[1..]);
    let half = if hour < 12 { "AM" } else { "PM" };
    let hour = if hour % 12 == 0 { 12 } else { hour % 12 };
    format!(
        "{weekday} {} {day} {hour}:{minute:02} {half}",
        MONTHS[(month - 1) as usize]
    )
}

#[cfg(test)]
#[path = "shutdown_tests.rs"]
mod tests;
