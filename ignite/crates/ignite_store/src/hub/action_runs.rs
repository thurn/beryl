//! The `action_runs` table: each request to run a dashboard action, from a button press or the
//! action's schedule, and what became of it (see `ignite_core::actions`).
//!
//! An action runs once at a time, so a request for an action that has a run in progress is
//! refused with that run. Runs of different actions, on one machine or on several, may be in
//! progress together. A run whose machine never takes it, or stops reporting on it, is
//! counted as failed when anything next reads the table, so a machine that restarted or went
//! offline in the middle of a run does not block the next one for good.

use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};

use ignite_core::actions::{
    ActionOrder, ActionProgress, ActionRun, LOG_LIMIT, RunState, SILENT_SECONDS, StepTime,
    UNCLAIMED_SECONDS,
};
use ignite_core::time::Timestamp;

use crate::{Result, StoreError};

/// How many runs the table keeps; older ones are deleted when a new one is requested.
const KEPT: i64 = 200;

const COLUMNS: &str = "id, action, machine, requested_by, requested_at, state, commit_sha, \
                       steps, finished_at, message";

/// Records a request to run `action` on `machine`, asked by `by`. When the action already has a
/// run that has not finished, nothing is recorded and that run is returned as the error.
pub fn request(
    conn: &Connection,
    action: &str,
    machine: &str,
    by: &str,
    now: Timestamp,
) -> Result<std::result::Result<ActionRun, ActionRun>> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    expire(&tx, now)?;
    let busy = tx
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM action_runs WHERE action = ?1 \
                 AND state IN ('queued', 'running') ORDER BY id LIMIT 1"
            ),
            [action],
            read,
        )
        .optional()?;
    if let Some(busy) = busy {
        return Ok(Err(busy?));
    }
    tx.execute(
        "INSERT INTO action_runs (action, machine, requested_by, requested_at, state, updated_at, \
         reported) VALUES (?1, ?2, ?3, ?4, 'queued', ?4, 0)",
        params![action, machine, by, now.to_string()],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "DELETE FROM action_runs WHERE id <= ?1 - ?2",
        params![id, KEPT],
    )?;
    let run = get_in(&tx, id)?.ok_or_else(|| StoreError::NotFound(format!("run {id}")))?;
    tx.commit()?;
    Ok(Ok(run))
}

/// The runs requested for `machine` that it has not been told about, marked as told.
pub fn take_orders(conn: &Connection, machine: &str, now: Timestamp) -> Result<Vec<ActionOrder>> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    expire(&tx, now)?;
    let orders = {
        let mut statement = tx.prepare(
            "SELECT id, action FROM action_runs WHERE machine = ?1 AND state = 'queued' \
             AND delivered_at IS NULL ORDER BY id",
        )?;
        let rows = statement.query_map([machine], |row| {
            Ok(ActionOrder {
                run: row.get(0)?,
                action: row.get(1)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for order in &orders {
        tx.execute(
            "UPDATE action_runs SET delivered_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![order.run, now.to_string()],
        )?;
    }
    tx.commit()?;
    Ok(orders)
}

/// Applies `machine`'s report on a run. A report on a run that has already finished changes
/// nothing, and a report from a machine other than the run's is [`StoreError::Rejected`].
pub fn progress(
    conn: &Connection,
    machine: &str,
    report: &ActionProgress,
    now: Timestamp,
) -> Result<ActionRun> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let mut run = get_in(&tx, report.run)?
        .ok_or_else(|| StoreError::NotFound(format!("run {}", report.run)))?;
    if run.machine != machine {
        return Err(StoreError::Rejected(format!(
            "run {} belongs to {}",
            run.id, run.machine
        )));
    }
    if run.state.finished() {
        return Ok(run);
    }
    if let Some(step) = &report.step
        && run.steps.last().is_none_or(|last| &last.name != step)
    {
        close_step(&mut run.steps, now);
        run.steps.push(StepTime {
            name: step.clone(),
            started_at: now,
            ended_at: None,
        });
    }
    run.state = report.state;
    if report.commit.is_some() {
        run.commit.clone_from(&report.commit);
    }
    let log = report.log.as_deref().map(log_tail);
    if run.state.finished() {
        close_step(&mut run.steps, now);
        run.finished_at = Some(now);
        run.message.clone_from(&report.message);
    }
    let steps =
        serde_json::to_string(&run.steps).map_err(|e| StoreError::Invalid(e.to_string()))?;
    tx.execute(
        "UPDATE action_runs SET state = ?2, updated_at = ?3, commit_sha = ?4, steps = ?5, \
         finished_at = ?6, message = ?7, log = COALESCE(?8, log) WHERE id = ?1",
        params![
            run.id,
            run.state.as_str(),
            now.to_string(),
            run.commit.as_ref().map(ToString::to_string),
            steps,
            run.finished_at.map(|at| at.to_string()),
            run.message,
            log,
        ],
    )?;
    tx.commit()?;
    Ok(run)
}

/// The newest run of `action`.
pub fn latest(conn: &Connection, action: &str, now: Timestamp) -> Result<Option<ActionRun>> {
    expire(conn, now)?;
    let run = conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM action_runs WHERE action = ?1 ORDER BY id DESC LIMIT 1"
            ),
            [action],
            read,
        )
        .optional()?;
    run.transpose()
}

/// Each step's length in seconds in the newest run of `action` that succeeded, in order.
pub fn estimate(conn: &Connection, action: &str) -> Result<Vec<(String, f64)>> {
    let run = conn
        .query_row(
            &format!(
                "SELECT {COLUMNS} FROM action_runs WHERE action = ?1 AND state = 'succeeded' \
                 ORDER BY id DESC LIMIT 1"
            ),
            [action],
            read,
        )
        .optional()?
        .transpose()?;
    Ok(run.map_or_else(Vec::new, |run| {
        run.steps
            .iter()
            .filter_map(|step| {
                let ended = step.ended_at?;
                Some((step.name.clone(), ended.seconds_since(step.started_at)))
            })
            .collect()
    }))
}

/// The newest run of `action` that ran its command to an end. A skipped run, which ran
/// nothing, says nothing about whether the action works, so it is passed over.
pub fn latest_finished(conn: &Connection, action: &str) -> Result<Option<ActionRun>> {
    conn.query_row(
        &format!(
            "SELECT {COLUMNS} FROM action_runs WHERE action = ?1 \
             AND state IN ('succeeded', 'failed') ORDER BY id DESC LIMIT 1"
        ),
        [action],
        read,
    )
    .optional()?
    .transpose()
}

/// The finished runs that upkeep has not yet looked at for a failure ticket, oldest first. Runs
/// whose machine never took them or went silent are counted as failed first, so they are among
/// them.
pub fn unreported(conn: &Connection, now: Timestamp) -> Result<Vec<ActionRun>> {
    expire(conn, now)?;
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM action_runs WHERE reported = 0 \
         AND state IN ('succeeded', 'failed', 'skipped') ORDER BY id"
    ))?;
    let runs = statement
        .query_map([], read)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    runs.into_iter().collect()
}

/// Records that upkeep has looked at run `id`, so [`unreported`] no longer lists it.
pub fn mark_reported(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE action_runs SET reported = 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// The run `id`.
pub fn get(conn: &Connection, id: i64) -> Result<Option<ActionRun>> {
    get_in(conn, id)
}

/// The end of the output of run `id`, once it has finished.
pub fn log(conn: &Connection, id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT log FROM action_runs WHERE id = ?1", [id], |row| {
            row.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten())
}

/// Counts as failed each run whose machine has not taken it within
/// [`UNCLAIMED_SECONDS`], or has not reported on it within [`SILENT_SECONDS`].
fn expire(conn: &Connection, now: Timestamp) -> Result<()> {
    let unclaimed = now.plus_seconds(-UNCLAIMED_SECONDS).to_string();
    let silent = now.plus_seconds(-SILENT_SECONDS).to_string();
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS}, delivered_at IS NULL FROM action_runs \
         WHERE (state = 'queued' AND delivered_at IS NULL AND requested_at < ?1) \
            OR (state IN ('queued', 'running') AND delivered_at IS NOT NULL AND updated_at < ?2)"
    ))?;
    let stale = statement
        .query_map(params![unclaimed, silent], |row| {
            Ok((read(row)?, row.get::<_, bool>(10)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (run, unclaimed) in stale {
        let mut run = run?;
        let message = lost_message(&run.machine, unclaimed);
        close_step(&mut run.steps, now);
        let steps =
            serde_json::to_string(&run.steps).map_err(|e| StoreError::Invalid(e.to_string()))?;
        conn.execute(
            "UPDATE action_runs SET state = 'failed', finished_at = ?2, updated_at = ?2, \
             message = ?3, steps = ?4 WHERE id = ?1",
            params![run.id, now.to_string(), message, steps],
        )?;
    }
    Ok(())
}

/// The message of a run that [`expire`] counted as failed: its machine never took it
/// (`unclaimed`), or stopped reporting on it.
fn lost_message(machine: &str, unclaimed: bool) -> String {
    if unclaimed {
        format!("{machine} did not start the run")
    } else {
        format!("{machine} stopped reporting on the run")
    }
}

/// Whether `run` failed because the hub counted it as failed when its machine never took it or
/// stopped reporting on it, rather than because its command failed. The message is the record:
/// only [`expire`] writes these two, and a daemon's report says how its command ended.
pub fn lost(run: &ActionRun) -> bool {
    run.state == RunState::Failed
        && run.message.as_deref().is_some_and(|message| {
            message == lost_message(&run.machine, true)
                || message == lost_message(&run.machine, false)
        })
}

/// The newest run of `action` before run `before` that ran its command to an end or was lost
/// (see [`latest_finished`]).
pub fn previous_finished(
    conn: &Connection,
    action: &str,
    before: i64,
) -> Result<Option<ActionRun>> {
    conn.query_row(
        &format!(
            "SELECT {COLUMNS} FROM action_runs WHERE action = ?1 AND id < ?2 \
             AND state IN ('succeeded', 'failed') ORDER BY id DESC LIMIT 1"
        ),
        params![action, before],
        read,
    )
    .optional()?
    .transpose()
}

fn close_step(steps: &mut [StepTime], now: Timestamp) {
    if let Some(last) = steps.last_mut()
        && last.ended_at.is_none()
    {
        last.ended_at = Some(now);
    }
}

/// The last [`LOG_LIMIT`] bytes of `log`, starting at a character boundary.
fn log_tail(log: &str) -> String {
    let mut start = log.len().saturating_sub(LOG_LIMIT);
    while !log.is_char_boundary(start) {
        start += 1;
    }
    log[start..].to_owned()
}

fn get_in(conn: &Connection, id: i64) -> Result<Option<ActionRun>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM action_runs WHERE id = ?1"),
        [id],
        read,
    )
    .optional()?
    .transpose()
}

/// One row as a run; a row this build cannot read is [`StoreError::Invalid`].
fn read(row: &Row) -> rusqlite::Result<Result<ActionRun>> {
    let state: String = row.get(5)?;
    let requested_at: String = row.get(4)?;
    let commit: Option<String> = row.get(6)?;
    let steps: String = row.get(7)?;
    let finished_at: Option<String> = row.get(8)?;
    let id: i64 = row.get(0)?;
    let (action, machine, requested_by, message) =
        (row.get(1)?, row.get(2)?, row.get(3)?, row.get(9)?);
    let invalid = |what: &str| StoreError::Invalid(format!("action run {id}: bad {what}"));
    Ok((|| {
        Ok(ActionRun {
            id,
            action,
            machine,
            requested_by,
            requested_at: Timestamp::parse(&requested_at).map_err(|_| invalid("requested_at"))?,
            state: RunState::parse(&state).ok_or_else(|| invalid("state"))?,
            commit: commit
                .map(|commit| commit.parse().map_err(|_| invalid("commit")))
                .transpose()?,
            steps: serde_json::from_str(&steps).map_err(|_| invalid("steps"))?,
            finished_at: finished_at
                .map(|at| Timestamp::parse(&at).map_err(|_| invalid("finished_at")))
                .transpose()?,
            message,
        })
    })())
}

#[cfg(test)]
#[path = "action_runs_tests.rs"]
mod tests;
