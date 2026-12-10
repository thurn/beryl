//! Handles: operations that outlived a client's wait, with their replies once finished.

use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};

use ignite_core::time::Timestamp;

use crate::Result;
use crate::local::rows;

/// Finished handles older than this many days are deleted from the local database, unless a CLI
/// worker turn has not yet collected them.
pub const KEEP_DAYS: f64 = 2.0;

/// How many handles one transaction of [`prune`] deletes, and how many such transactions one
/// call runs, so the local database's write lock is held only briefly per batch.
const PRUNE_BATCH: i64 = 2_000;
const PRUNE_BATCHES: usize = 50;

/// Key in `meta` holding the highest handle number ever pruned, so [`highest_number`] never
/// moves backwards after old handles are deleted.
const HIGHEST_META_KEY: &str = "highest_handle_number";

const COLUMNS: &str = "id, verb, session, tree, state, exit, reply, started_at, finished_at, pid, executable, protocol";

fn handle(row: &Row) -> rusqlite::Result<rows::Handle> {
    Ok(rows::Handle {
        id: row.get(0)?,
        verb: row.get(1)?,
        session: row.get(2)?,
        tree: row.get(3)?,
        state: row.get(4)?,
        exit: row.get(5)?,
        reply: row.get(6)?,
        started_at: row.get(7)?,
        finished_at: row.get(8)?,
        pid: row.get(9)?,
        executable: row.get(10)?,
        protocol: row.get(11)?,
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<rows::Handle>> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM handles WHERE id = ?1"),
            [id],
            handle,
        )
        .optional()?)
}

/// Inserts the handle or replaces every column of the existing row, as when it finishes.
pub fn upsert(conn: &Connection, handle: &rows::Handle) -> Result<()> {
    conn.execute(
        &format!(
            "INSERT OR REPLACE INTO handles ({COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
        ),
        params![
            handle.id,
            handle.verb,
            handle.session,
            handle.tree,
            handle.state,
            handle.exit,
            handle.reply,
            handle.started_at,
            handle.finished_at,
            handle.pid,
            handle.executable,
            handle.protocol,
        ],
    )?;
    Ok(())
}

/// The verb process that runs a handle's verb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: i64,
    /// The Ignite commit of its executable.
    pub executable: String,
    /// The host protocol version it speaks.
    pub protocol: i64,
}

/// Records the verb process of a running handle. False, and nothing changed, when the handle is
/// unknown or no longer running.
pub fn set_process(conn: &Connection, id: &str, process: &Process) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE handles SET pid = ?2, executable = ?3, protocol = ?4 \
         WHERE id = ?1 AND state = 'running'",
        params![id, process.pid, process.executable, process.protocol],
    )?;
    Ok(changed == 1)
}

/// How a handle's operation ended, as its verb process writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending<'a> {
    /// `done`, `stopped` or `incomplete`.
    pub state: &'a str,
    pub exit: i64,
    /// JSON: the reply.
    pub reply: &'a str,
    pub finished_at: &'a str,
}

/// Writes how a running handle's operation ended, in one transaction, replacing the request its
/// `reply` held while it ran. False, and nothing changed, when the handle is unknown or no
/// longer running, as when someone else ended it first.
pub fn finish_running(conn: &Connection, id: &str, ending: &Ending) -> Result<bool> {
    let transaction = conn.unchecked_transaction()?;
    let changed = transaction.execute(
        "UPDATE handles SET state = ?2, exit = ?3, reply = ?4, finished_at = ?5 \
         WHERE id = ?1 AND state = 'running'",
        params![
            id,
            ending.state,
            ending.exit,
            ending.reply,
            ending.finished_at
        ],
    )?;
    transaction.commit()?;
    Ok(changed == 1)
}

/// The handles still running, oldest first: what a restarted daemon must find out about.
pub fn running(conn: &Connection) -> Result<Vec<rows::Handle>> {
    let mut statement = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM handles WHERE state = 'running' ORDER BY started_at, id"
    ))?;
    let handles = statement
        .query_map([], handle)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(handles)
}

/// The newest `limit` handles of `verb` that finished with a reply or whose process died, newest
/// first. Handles stopped on purpose, as when a newer tip replaced a round, are left out.
pub fn ended(conn: &Connection, verb: &str, limit: usize) -> Result<Vec<rows::Handle>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM handles
         WHERE state IN ('done', 'incomplete') AND verb = ?1 AND finished_at IS NOT NULL
         ORDER BY finished_at DESC, id DESC LIMIT ?2"
    ))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let handles = statement
        .query_map(params![verb, limit], handle)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(handles)
}

/// The numeric suffix of a handle ID such as `L-189`, if any.
fn id_number(id: &str) -> Option<u64> {
    id.split_once('-')?.1.parse().ok()
}

/// The highest number in any handle's ID, such as 189 for `L-189`, or 0 with no handles. A
/// restarted daemon numbers its next handle above it, so IDs only grow across restarts even
/// after old handles are pruned.
pub fn highest_number(conn: &Connection) -> Result<u64> {
    let highest: i64 = conn.query_row(
        "SELECT COALESCE(MAX(CAST(substr(id, instr(id, '-') + 1) AS INTEGER)), 0) FROM handles",
        [],
        |row| row.get(0),
    )?;
    let recorded: u64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [HIGHEST_META_KEY],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    Ok(u64::try_from(highest).unwrap_or(0).max(recorded))
}

/// Deletes finished handles older than [`KEEP_DAYS`] days that no CLI worker turn is waiting to
/// collect, in up to [`PRUNE_BATCHES`] batches of [`PRUNE_BATCH`] rows. Before deleting a batch,
/// records its highest handle number in `meta` so [`highest_number`] never decreases. Returns
/// how many handles were deleted.
pub fn prune(conn: &Connection, now: Timestamp) -> Result<u64> {
    let cutoff = now.plus_seconds(-KEEP_DAYS * 86_400.0).to_string();
    let mut deleted = 0;
    for _ in 0..PRUNE_BATCHES {
        let mut ids: Vec<String> = {
            let mut select = conn.prepare_cached(
                "SELECT id FROM handles
                 WHERE state != 'running'
                   AND finished_at IS NOT NULL
                   AND finished_at < ?1
                   AND NOT EXISTS (SELECT 1 FROM cli_verb_results WHERE handle = handles.id)
                 LIMIT ?2",
            )?;
            let rows = select.query_map(params![cutoff, PRUNE_BATCH], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let remaining = PRUNE_BATCH - ids.len() as i64;
        if remaining > 0 {
            let mut select = conn.prepare_cached(
                "SELECT id FROM handles
                 WHERE state != 'running'
                   AND finished_at IS NULL
                   AND started_at < ?1
                   AND NOT EXISTS (SELECT 1 FROM cli_verb_results WHERE handle = handles.id)
                 LIMIT ?2",
            )?;
            let rows = select.query_map(params![cutoff, remaining], |row| row.get(0))?;
            for id in rows {
                ids.push(id?);
            }
        }
        if ids.is_empty() {
            break;
        }
        let batch_max = ids.iter().filter_map(|id| id_number(id)).max().unwrap_or(0);
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        if batch_max > 0 {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value
                 WHERE CAST(value AS INTEGER) < CAST(excluded.value AS INTEGER)",
                params![HIGHEST_META_KEY, batch_max.to_string()],
            )?;
        }
        {
            let mut delete = tx.prepare_cached("DELETE FROM handles WHERE id = ?1")?;
            for id in &ids {
                delete.execute([id])?;
            }
        }
        tx.commit()?;
        deleted += ids.len() as u64;
        if (ids.len() as i64) < PRUNE_BATCH {
            break;
        }
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::open_in_memory;

    fn running_handle(id: &str, at: &str) -> rows::Handle {
        rows::Handle {
            id: id.to_owned(),
            verb: "land".to_owned(),
            session: Some("local_a".to_owned()),
            tree: Some("tree-01".to_owned()),
            state: "running".to_owned(),
            exit: None,
            reply: None,
            started_at: at.to_owned(),
            finished_at: None,
            pid: None,
            executable: None,
            protocol: None,
        }
    }

    #[test]
    fn a_finished_handle_keeps_its_reply_and_leaves_the_running_list() {
        let conn = open_in_memory().unwrap();
        upsert(&conn, &running_handle("L-2", "t2")).unwrap();
        upsert(&conn, &running_handle("L-1", "t1")).unwrap();
        let ids: Vec<String> = running(&conn).unwrap().into_iter().map(|h| h.id).collect();
        assert_eq!(ids, ["L-1", "L-2"]);

        let mut done = running_handle("L-1", "t1");
        done.state = "done".to_owned();
        done.exit = Some(2);
        done.reply = Some("{\"exit\":2}".to_owned());
        done.finished_at = Some("t3".to_owned());
        upsert(&conn, &done).unwrap();
        assert_eq!(get(&conn, "L-1").unwrap(), Some(done));
        assert_eq!(running(&conn).unwrap().len(), 1);
        assert_eq!(get(&conn, "L-9").unwrap(), None);
    }

    #[test]
    fn a_verb_process_records_itself_and_ends_its_running_handle_once() {
        let conn = open_in_memory().unwrap();
        upsert(&conn, &running_handle("L-1", "t1")).unwrap();
        let process = Process {
            pid: 42,
            executable: "1a2b3c4".to_owned(),
            protocol: 1,
        };
        assert!(set_process(&conn, "L-1", &process).unwrap());
        assert!(!set_process(&conn, "L-9", &process).unwrap());
        let ending = Ending {
            state: "done",
            exit: 0,
            reply: "{}",
            finished_at: "t2",
        };
        assert!(finish_running(&conn, "L-1", &ending).unwrap());
        let row = get(&conn, "L-1").unwrap().unwrap();
        assert_eq!(
            (row.state.as_str(), row.exit, row.reply.as_deref(), row.pid),
            ("done", Some(0), Some("{}"), Some(42))
        );
        assert_eq!(row.executable.as_deref(), Some("1a2b3c4"));
        assert!(!finish_running(&conn, "L-1", &ending).unwrap());
        assert!(!set_process(&conn, "L-1", &process).unwrap());
    }

    #[test]
    fn prune_deletes_old_finished_handles_and_preserves_running_uncollected_and_high_water_mark() {
        let conn = open_in_memory().unwrap();
        let start: Timestamp = "2026-11-18T00:00:00.000Z".parse().unwrap();
        let old_ts = start.to_string();
        let fresh_ts = start.plus_seconds(2.0 * 86_400.0).to_string();

        // Old finished handle (highest number): deleted, but its number stays in `highest_number`.
        let mut old_done = running_handle("L-50", &old_ts);
        old_done.state = "done".to_owned();
        old_done.finished_at = Some(old_ts.clone());
        upsert(&conn, &old_done).unwrap();

        // Old finished handle with no finished_at: deleted using started_at.
        let mut old_no_finish = running_handle("L-40", &old_ts);
        old_no_finish.state = "stopped".to_owned();
        upsert(&conn, &old_no_finish).unwrap();

        // Old running handle: kept.
        upsert(&conn, &running_handle("L-10", &old_ts)).unwrap();

        // Recent finished handle: kept.
        let mut fresh_done = running_handle("L-20", &fresh_ts);
        fresh_done.state = "done".to_owned();
        fresh_done.finished_at = Some(fresh_ts);
        upsert(&conn, &fresh_done).unwrap();

        // Old finished handle still awaiting collection by a CLI worker turn: kept.
        let mut uncollected = running_handle("L-30", &old_ts);
        uncollected.state = "done".to_owned();
        uncollected.finished_at = Some(old_ts);
        upsert(&conn, &uncollected).unwrap();
        conn.execute(
            "INSERT INTO cli_verb_results (handle, session, turn) VALUES ('L-30', 'cli-1', 1)",
            [],
        )
        .unwrap();

        let now = start.plus_seconds(3.0 * 86_400.0);
        assert_eq!(prune(&conn, now).unwrap(), 2);
        assert_eq!(get(&conn, "L-50").unwrap(), None);
        assert_eq!(get(&conn, "L-40").unwrap(), None);
        assert!(get(&conn, "L-10").unwrap().is_some(), "running kept");
        assert!(get(&conn, "L-20").unwrap().is_some(), "fresh kept");
        assert!(get(&conn, "L-30").unwrap().is_some(), "uncollected kept");
        assert_eq!(highest_number(&conn).unwrap(), 50);
    }
}
