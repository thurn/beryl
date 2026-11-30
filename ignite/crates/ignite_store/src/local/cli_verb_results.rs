//! Handles a CLI worker was given and has yet to collect or see in its resume prompt.

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;

/// The turn that would receive a handle for a new command.
pub fn active_turn(conn: &Connection, session: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT turn FROM cli_slots WHERE session = ?1 AND state IN ('starting', 'running')",
            [session],
            |row| row.get(0),
        )
        .optional()?)
}

/// Records a handoff if the turn that started the command is still active.
pub fn hand_off(conn: &Connection, handle: &str, session: &str, turn: i64) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO cli_verb_results (handle, session, turn)
         SELECT ?1, session, turn FROM cli_slots
         WHERE session = ?2 AND turn = ?3 AND state IN ('starting', 'running')",
        params![handle, session, turn],
    )?;
    Ok(())
}

/// Records that the owner got the reply. The handle itself remains available to wait on.
pub fn collect(conn: &Connection, handle: &str, session: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM cli_verb_results WHERE handle = ?1 AND session = ?2",
        params![handle, session],
    )?;
    Ok(())
}

/// The finished, uncollected handles handed back during this turn and their verbs.
pub fn completed(conn: &Connection, session: &str, turn: i64) -> Result<Vec<(String, String)>> {
    let mut statement = conn.prepare(
        "SELECT handles.id, handles.verb FROM cli_verb_results
         JOIN handles ON handles.id = cli_verb_results.handle
         WHERE cli_verb_results.session = ?1 AND cli_verb_results.turn = ?2
           AND handles.state <> 'running' AND handles.reply IS NOT NULL
         ORDER BY handles.started_at, handles.id",
    )?;
    let results = statement
        .query_map(params![session, turn], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

/// Forget the handoffs after their prompt is recorded or when the turn will not deliver them.
pub fn end_turn(conn: &Connection, session: &str, turn: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM cli_verb_results WHERE session = ?1 AND turn = ?2",
        params![session, turn],
    )?;
    Ok(())
}

/// Forget outstanding handoffs when this session leaves the pool.
pub fn discard(conn: &Connection, session: &str) -> Result<()> {
    conn.execute("DELETE FROM cli_verb_results WHERE session = ?1", [session])?;
    Ok(())
}

/// The actual replies of the turn's finished, uncollected handles, in launch order.
pub fn replies(
    conn: &Connection,
    session: &str,
    turn: i64,
) -> Result<Vec<(String, String, String)>> {
    let mut statement = conn.prepare(
        "SELECT handles.id, handles.verb, handles.reply FROM cli_verb_results
         JOIN handles ON handles.id = cli_verb_results.handle
         WHERE cli_verb_results.session = ?1 AND cli_verb_results.turn = ?2
           AND handles.state <> 'running' AND handles.reply IS NOT NULL
         ORDER BY handles.started_at, handles.id",
    )?;
    let results = statement
        .query_map(params![session, turn], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}
