//! Requests the runs of scheduled dashboard actions that are due (see
//! `ignite_core::action_schedule`).
//!
//! Each pass looks at every action in `[actions]` with `every_minutes` or `at`, and requests a
//! run of each one that is due, as a button press does, with the requester `ignite-schedule`.
//! The request is refused while the action's last run is open, so a press and a scheduled run
//! never overlap.

use rusqlite::Connection;

use ignite_core::action_schedule::{NextRun, next_run};
use ignite_core::actions::Actions;
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::action_runs;

use super::schedules::SCHEDULE;

/// Requests each scheduled run that is due and returns the IDs of the runs requested.
/// `offset_minutes` is the hub's local time minus UTC, against which `at` is read.
pub fn request_due(
    conn: &Connection,
    actions: &Actions,
    now: Timestamp,
    offset_minutes: i32,
) -> Result<Vec<i64>> {
    let mut requested = Vec::new();
    for action in &actions.run {
        if action.every_minutes.is_none() && action.at.is_none() {
            continue;
        }
        let latest = action_runs::latest(conn, &action.id, now)?;
        let open = latest.as_ref().is_some_and(|run| !run.state.finished());
        let last = latest.map(|run| run.requested_at);
        if next_run(action, last, open, now, offset_minutes) != Some(NextRun::Now) {
            continue;
        }
        if let Ok(run) =
            action_runs::request(conn, &action.id, &action.machine, SCHEDULE.actor, now)?
        {
            requested.push(run.id);
        }
    }
    Ok(requested)
}
