//! The Fleet page's "Scheduled commands" section: one row for each dashboard action in
//! `ignite.toml` that has a schedule (`every_minutes` or `at`), with its machine, its schedule,
//! its last run's result, commit and age, and when its next run is due (see
//! `ignite_core::action_schedule`).

use rusqlite::Connection;

use ignite_core::action_schedule::{NextRun, next_run};
use ignite_core::actions::{Action, ActionRun, Actions, RunState};
use ignite_core::time::Timestamp;
use ignite_store::hub::action_runs;

use super::attention::age;
use super::components::{self as c, Tone, esc};
use super::data::ReadError;

/// How many characters of a commit the section shows.
const SHORT_COMMIT: usize = 7;

/// The section, or nothing when no action has a schedule. `offset_minutes` is the hub's local
/// time minus UTC, against which an action's `at` is read.
pub fn section(
    conn: &Connection,
    actions: &Actions,
    now: Timestamp,
    offset_minutes: i32,
) -> Result<String, ReadError> {
    let scheduled: Vec<&Action> = actions
        .run
        .iter()
        .filter(|action| action.every_minutes.is_some() || action.at.is_some())
        .collect();
    if scheduled.is_empty() {
        return Ok(String::new());
    }
    let mut rows = Vec::new();
    for action in &scheduled {
        let latest = action_runs::latest(conn, &action.id, now)?;
        rows.push(row(action, latest.as_ref(), now, offset_minutes));
    }
    Ok(c::section(
        "Scheduled commands",
        &c::rows(rows),
        Some(scheduled.len()),
        None,
        2,
    ))
}

fn row(action: &Action, latest: Option<&ActionRun>, now: Timestamp, offset: i32) -> String {
    let main = c::mono(&action.id)
        + &c::muted(&format!(
            " · {} · {}",
            esc(&action.machine),
            esc(&schedule_text(action))
        ));
    let last = latest.map_or_else(|| c::muted("Never run"), |run| last_run(run, now));
    let open = latest.is_some_and(|run| !run.state.finished());
    let next = match next_run(
        action,
        latest.map(|run| run.requested_at),
        open,
        now,
        offset,
    ) {
        Some(NextRun::Now) => "Next due now".to_owned(),
        Some(NextRun::At(at)) => format!("Next in {}", age(at, Some(&now.to_string()))),
        Some(NextRun::AfterOpenRun) => "Next after this run".to_owned(),
        None => String::new(),
    };
    c::row(&main, &(last + &c::muted(&format!(" · {next}"))), None)
}

/// The last run's result, its commit and how long ago it was requested.
fn last_run(run: &ActionRun, now: Timestamp) -> String {
    let (tone, label) = match run.state {
        RunState::Queued => (Tone::Neutral, "Queued"),
        RunState::Running => (Tone::Blue, "Running"),
        RunState::Succeeded => (Tone::Green, "Succeeded"),
        RunState::Failed => (Tone::Red, "Failed"),
        RunState::Skipped => (Tone::Neutral, "Skipped"),
    };
    let commit = run.commit.as_ref().map_or_else(String::new, |commit| {
        let text = commit.to_string();
        format!(" {}", c::mono(&text[..text.len().min(SHORT_COMMIT)]))
    });
    let when = run.finished_at.unwrap_or(run.requested_at).to_string();
    c::dot(tone, label, run.message.as_deref())
        + &commit
        + &c::muted(&format!(" {} ago", age(now, Some(&when))))
}

/// The schedule as a person would say it: `every 30 min`, `every 2 h` or `daily 02:00`.
fn schedule_text(action: &Action) -> String {
    match (action.every_minutes, action.at.as_deref()) {
        (Some(minutes), _) if minutes >= 60 && minutes % 60 == 0 => {
            format!("every {} h", minutes / 60)
        }
        (Some(minutes), _) => format!("every {minutes} min"),
        (None, Some(at)) => format!("daily {at}"),
        (None, None) => String::new(),
    }
}
