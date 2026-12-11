//! Requests the runs of scheduled dashboard actions that are due (see
//! `ignite_core::action_schedule`).
//!
//! Each pass looks at every action in `[actions]` with `every_minutes` or `at`, and requests a
//! run of each one that is due, as a button press does, with the requester `ignite-schedule`.
//! The request is refused while the action's last run is open, so a press and a scheduled run
//! never overlap.
//!
//! A button press that fails shows red in the settings menu, where the person who pressed it
//! sees it. A scheduled run that fails at night has nobody watching, so [`report_failures`]
//! files a ticket for it, labelled `schedule:<action id>`, with the end of the run's output.
//! The ticket's signature is [`CATEGORY`] with the action's ID as its subject, so while it is
//! open each later failure of the action adds a comment to it instead of filing another (see
//! `filing`). Upkeep closes the ticket by itself once a later run of the action has succeeded
//! and no run has failed for an hour ([`verdict`], called from `clearing_kinds`).
//!
//! The ticket's alert was right in its first weeks, but nobody could act on it: every action
//! ran with `ref = "master"`, and the actions, or the commands they ran, had been added on the
//! integration branch, which `master` trails by hours. Each run executed `master`'s older code,
//! failed, and filed a ticket that the worker closed with nothing to do because the fix was
//! already on its way. The daemon now reports such a run as skipped instead of running it
//! (`RunState::Skipped`, decided in the daemon's `ActionRunner::not_listed`), and a skipped run
//! files nothing here, so a ticket means the action failed at code that lists it.
//!
//! The next tickets the workers closed with nothing to do came from lost runs: runs that the
//! hub counted as failed because their machine stopped reporting on them, or never took them
//! (`action_runs::lost`). Each was a daemon restarting in the middle of a run, the next run
//! succeeded, and the action and its command were fine. A machine that stays silent already
//! has its own "stopped reporting" ticket from `silent`, so a lost run says nothing about the
//! action. A lost run therefore files only when the action's run before it also failed, which
//! catches an action whose run itself stops the daemon or keeps its machine from taking it.

use rusqlite::Connection;

use ignite_core::action_schedule::{NextRun, next_run};
use ignite_core::actions::{ActionRun, Actions, RunState};
use ignite_core::pins::machine_label;
use ignite_core::protocol::tickets::{TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::action_runs;

use super::clearing_kinds::Verdict;
use super::filing::{self, Filed, Filing, UPKEEP};
use super::schedules::SCHEDULE;
use super::signature::Signature;

/// The signature category of a failed scheduled run's ticket, whose subject is the action's ID.
pub const CATEGORY: &str = "scheduled-action";

/// How much of the end of a failed run's output its ticket quotes, in bytes.
pub const LOG_TAIL: usize = 4 * 1024;

/// The label on the ticket for action `id`'s failures.
pub fn label(id: &str) -> String {
    format!("schedule:{id}")
}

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

/// Looks at every finished run that upkeep has not yet looked at, and files or adds to the
/// action's failure ticket for each scheduled run that failed. A run that a person requested,
/// that succeeded, or that was skipped because its commit does not list the action yet, files
/// nothing, and neither does a lost run whose previous run did not fail. Each run is looked at
/// once.
pub fn report_failures(
    conn: &mut Connection,
    actions: &Actions,
    now: Timestamp,
) -> Result<Vec<Filed>> {
    let mut filed = Vec::new();
    for run in action_runs::unreported(conn, now)? {
        if run.requested_by == SCHEDULE.actor
            && run.state == RunState::Failed
            && (!action_runs::lost(&run) || previous_failed(conn, &run)?)
        {
            let log = action_runs::log(conn, run.id)?;
            let filing = failure_filing(actions, &run, log.as_deref());
            filed.push(filing::file(conn, UPKEEP, &filing, now)?);
        }
        // Marked after filing: if the hub stops in between, the next pass files the same run
        // again, which its evidence turns into no change.
        action_runs::mark_reported(conn, run.id)?;
    }
    Ok(filed)
}

/// Whether the run of `run`'s action before it failed, however it was requested.
fn previous_failed(conn: &Connection, run: &ActionRun) -> Result<bool> {
    Ok(action_runs::previous_finished(conn, &run.action, run.id)?
        .is_some_and(|previous| previous.state == RunState::Failed))
}

fn failure_filing(actions: &Actions, run: &ActionRun, log: Option<&str>) -> Filing {
    let label_text = actions
        .run
        .iter()
        .find(|action| action.id == run.action)
        .map_or(run.action.as_str(), |action| action.label.as_str());
    let commit = run.commit.as_ref().map_or_else(
        || "no commit reported".to_owned(),
        |c| format!("commit {c}"),
    );
    let finished = run
        .finished_at
        .map_or_else(|| "an unknown time".to_owned(), |at| at.to_string());
    let message = run.message.as_deref().unwrap_or("no message");
    let output = match log.map(tail) {
        Some(text) if !text.trim().is_empty() => format!(
            "The end of its output:\n\n~~~~text\n{}\n~~~~",
            text.trim_end()
        ),
        _ => "It reported no output.".to_owned(),
    };
    let body = format!(
        "Run {id} of the scheduled action `{action}` ({label_text}) on machine {machine} \
         failed at {finished}, at {commit}: {message}. Its schedule requested it at \
         {requested}.\n\n{output}\n\n\
         While this ticket is open, each later failure of the action adds a comment here. \
         Upkeep closes it by itself an hour after a later run of the action succeeds.",
        id = run.id,
        action = run.action,
        machine = run.machine,
        requested = run.requested_at,
    );
    Filing {
        signature: Signature::of_subject(&run.action, CATEGORY),
        evidence: format!("run {}", run.id),
        fields: TicketFields {
            title: Some(format!("Scheduled action {label_text} failed")),
            body: Some(body),
            ticket_type: Some(TicketType::Bug),
            priority: Some(1),
            // The action is declared to run on its machine, so the worker who looks into the
            // failure needs that machine to run it again.
            labels: Some(vec![label(&run.action), machine_label(&run.machine)]),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: false,
        person: false,
    }
}

/// The last [`LOG_TAIL`] bytes of `log`, starting at a character boundary.
fn tail(log: &str) -> &str {
    let mut start = log.len().saturating_sub(LOG_TAIL);
    while !log.is_char_boundary(start) {
        start += 1;
    }
    &log[start..]
}

/// Whether action `id` still fails, for its ticket whose newest sighting was at `sighted`: it
/// has cleared when its newest finished run succeeded and finished after that.
pub fn verdict(conn: &Connection, id: &str, sighted: Timestamp) -> Result<Verdict> {
    Ok(match action_runs::latest_finished(conn, id)? {
        Some(ActionRun {
            id: run,
            state: RunState::Succeeded,
            finished_at: Some(at),
            ..
        }) if at > sighted => Verdict::Cleared(format!(
            "run {run} of the action `{id}` succeeded at {at}, after its last failure."
        )),
        _ => Verdict::Present,
    })
}
