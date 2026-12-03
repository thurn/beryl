//! When a scheduled dashboard action is next due (see [`crate::actions`]).
//!
//! An action with `every_minutes` is due when that many minutes have passed since its last
//! request, or at once when it has never been requested. An action with `at = "HH:MM"` is due
//! once the hub's local time today has passed `HH:MM` and nothing has been requested since
//! that time today. A day the hub was down is caught up once, by the first pass after the time
//! of day, not once per missed day.
//!
//! Every request counts, whoever made it: a button press after the time of day stands in for
//! that day's scheduled run. No run is requested while the action's last run is still open,
//! which `ignite_store`'s request refuses anyway.

use crate::actions::{Action, minute_of_day};
use crate::time::Timestamp;

const MILLIS_PER_MINUTE: i64 = 60_000;
const MILLIS_PER_DAY: i64 = 24 * 60 * MILLIS_PER_MINUTE;

/// When an action's next scheduled run is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextRun {
    /// A run is due now, and the hub requests it on its next upkeep pass.
    Now,
    /// The next run is due at this time.
    At(Timestamp),
    /// The last run is still open; the next is due once it ends.
    AfterOpenRun,
}

/// The time the next run of `action` falls due, whether or not it has passed, given its last
/// request. `offset_minutes` is the hub's local time minus UTC. `None` for an action with no
/// schedule.
pub fn due_at(
    action: &Action,
    last_request: Option<Timestamp>,
    now: Timestamp,
    offset_minutes: i32,
) -> Option<Timestamp> {
    if let Some(every) = action.every_minutes {
        return Some(last_request.map_or(now, |last| last.plus_seconds(f64::from(every) * 60.0)));
    }
    let minute = minute_of_day(action.at.as_deref()?)?;
    let offset = i64::from(offset_minutes) * MILLIS_PER_MINUTE;
    let local_midnight = (now.millis() + offset).div_euclid(MILLIS_PER_DAY) * MILLIS_PER_DAY;
    let today =
        Timestamp::from_millis(local_midnight + i64::from(minute) * MILLIS_PER_MINUTE - offset);
    let done_today = now >= today && last_request.is_some_and(|last| last >= today);
    Some(if done_today {
        today.plus_seconds(86_400.0)
    } else {
        today
    })
}

/// When the next run of `action` is due, given the time of its last request and whether a run
/// of it is open. `None` for an action with no schedule.
pub fn next_run(
    action: &Action,
    last_request: Option<Timestamp>,
    open: bool,
    now: Timestamp,
    offset_minutes: i32,
) -> Option<NextRun> {
    let due = due_at(action, last_request, now, offset_minutes)?;
    Some(if open {
        NextRun::AfterOpenRun
    } else if due <= now {
        NextRun::Now
    } else {
        NextRun::At(due)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{ActionClass, ActionRef};

    fn action(every_minutes: Option<u32>, at: Option<&str>) -> Action {
        Action {
            id: "nightly".to_owned(),
            label: "Nightly".to_owned(),
            machine: "m1".to_owned(),
            command: vec!["make".to_owned()],
            steps: Vec::new(),
            limit_minutes: 60.0,
            every_minutes,
            at: at.map(str::to_owned),
            reference: ActionRef::Staging,
            class: ActionClass::Default,
        }
    }

    fn utc(text: &str) -> Timestamp {
        Timestamp::parse(text).unwrap()
    }

    #[test]
    fn an_action_without_a_schedule_is_never_due() {
        assert_eq!(
            next_run(
                &action(None, None),
                None,
                false,
                utc("2026-12-01T00:00:00Z"),
                0
            ),
            None
        );
    }

    #[test]
    fn an_interval_counts_from_the_last_request() {
        let every = action(Some(30), None);
        let t0 = utc("2026-12-01T10:00:00Z");
        assert_eq!(next_run(&every, None, false, t0, 0), Some(NextRun::Now));
        assert_eq!(
            next_run(&every, Some(t0), false, t0.plus_seconds(600.0), 0),
            Some(NextRun::At(t0.plus_seconds(1_800.0)))
        );
        assert_eq!(
            next_run(&every, Some(t0), false, t0.plus_seconds(1_800.0), 0),
            Some(NextRun::Now)
        );
    }

    #[test]
    fn an_open_run_holds_the_next_one_back() {
        let t0 = utc("2026-12-01T10:00:00Z");
        let later = t0.plus_seconds(86_400.0);
        assert_eq!(
            next_run(&action(Some(30), None), Some(t0), true, later, 0),
            Some(NextRun::AfterOpenRun)
        );
        assert_eq!(
            next_run(&action(None, Some("02:00")), Some(t0), true, later, 0),
            Some(NextRun::AfterOpenRun)
        );
    }

    #[test]
    fn a_daily_run_is_due_once_its_local_time_has_passed() {
        let daily = action(None, Some("02:00"));
        // The hub is at UTC-5, so 02:00 local is 07:00 UTC.
        let offset = -300;
        let yesterday = Some(utc("2026-12-01T07:00:00Z"));
        assert_eq!(
            next_run(
                &daily,
                yesterday,
                false,
                utc("2026-12-02T06:59:00Z"),
                offset
            ),
            Some(NextRun::At(utc("2026-12-02T07:00:00Z")))
        );
        assert_eq!(
            next_run(
                &daily,
                yesterday,
                false,
                utc("2026-12-02T07:00:00Z"),
                offset
            ),
            Some(NextRun::Now)
        );
        // Requested today, so the next is tomorrow's.
        let today = Some(utc("2026-12-02T07:01:00Z"));
        assert_eq!(
            next_run(&daily, today, false, utc("2026-12-02T12:00:00Z"), offset),
            Some(NextRun::At(utc("2026-12-03T07:00:00Z")))
        );
        // Late in the local evening the UTC date has moved on, but the local day has not.
        assert_eq!(
            next_run(&daily, today, false, utc("2026-12-03T04:00:00Z"), offset),
            Some(NextRun::At(utc("2026-12-03T07:00:00Z")))
        );
    }

    #[test]
    fn a_press_after_the_time_of_day_stands_in_for_the_run() {
        let daily = action(None, Some("02:00"));
        let pressed = Some(utc("2026-12-02T05:00:00Z"));
        assert_eq!(
            next_run(&daily, pressed, false, utc("2026-12-02T06:00:00Z"), 0),
            Some(NextRun::At(utc("2026-12-03T02:00:00Z")))
        );
    }

    #[test]
    fn missed_days_are_caught_up_once() {
        let daily = action(None, Some("02:00"));
        // The hub was down from the 1st to the afternoon of the 4th.
        let last = Some(utc("2026-12-01T02:00:00Z"));
        let back = utc("2026-12-04T15:00:00Z");
        assert_eq!(next_run(&daily, last, false, back, 0), Some(NextRun::Now));
        // The one catch-up run counts for today, so nothing more is due until tomorrow.
        assert_eq!(
            next_run(&daily, Some(back), false, back.plus_seconds(60.0), 0),
            Some(NextRun::At(utc("2026-12-05T02:00:00Z")))
        );
    }
}
