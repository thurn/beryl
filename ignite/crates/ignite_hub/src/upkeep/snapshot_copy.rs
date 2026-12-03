//! What a hub snapshot holds: the whole schema, and the rows of every table except the caches
//! and measurements in [`LEFT_OUT`], which the hub refills from the reports that keep arriving.
//!
//! A snapshot used to be `VACUUM INTO` of the whole database. On the hub's machine that was 16 GB,
//! about 14 GB of it in the tables now left out: the result cache alone was 6.7 GB and the
//! efficiency rows 4.6 GB. Each snapshot needed over 36 GB free and failed once the disk filled,
//! and the copy held a read transaction for minutes, which kept SQLite from checkpointing its
//! write-ahead log. Tickets, their history and comments, the feed, the fleet, check states,
//! regressions and records are all kept, as is any table added later unless it is listed here.
//!
//! A restored snapshot opens like the live database: every left-out table exists, empty, with
//! its indexes and triggers. Losing their rows costs time, not facts: cached results mean checks
//! run again, and the statistics that pick and schedule checks start over.

use std::path::Path;

use rusqlite::Connection;

use ignite_store::Result;

/// The tables whose rows a snapshot leaves out.
pub(super) const LEFT_OUT: &[&str] = &[
    // The result cache: a missing entry only means the check runs again.
    "results",
    // Efficiency rows the daemons export; reports read only recent ones.
    "metrics",
    // Check listings of each family, and their texts; daemons publish them again.
    "listings",
    "listing_texts",
    // Per-area run counts, per-check costs, tip family costs and compile measurements, which
    // selection and scheduling learn again from new runs.
    "check_stats",
    "check_costs",
    "tip_costs",
    "compile_units",
    // Each machine's resource samples, deleted within days anyway.
    "machine_snapshots",
    // Transcript digest lines, deleted a week after they arrive.
    "transcript_lines",
];

/// The SQL list of [`LEFT_OUT`], for `NOT IN`.
fn left_out_list() -> String {
    LEFT_OUT
        .iter()
        .map(|table| format!("'{table}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The bytes that the kept tables and their indexes take in `conn`'s database, from SQLite's page
/// statistics, which read no rows.
pub(super) fn kept_bytes(conn: &Connection) -> Result<u64> {
    let bytes: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(s.pgsize), 0) FROM dbstat('main', 1) s
             JOIN sqlite_master m ON m.name = s.name
             WHERE m.tbl_name NOT IN ({})",
            left_out_list()
        ),
        [],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(bytes).unwrap_or_default())
}

/// Writes a new database at `file` with `conn`'s schema and the rows of every table not in
/// [`LEFT_OUT`]. The rows are read in one read transaction, so they are consistent with each
/// other, and the hub's write lock is never taken: only `file` is written.
pub(super) fn write(conn: &Connection, file: &Path) -> Result<()> {
    let mut statement = conn.prepare(
        "SELECT type, name, sql FROM main.sqlite_master
         WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY rowid",
    )?;
    let schema: Vec<(String, String, String)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    drop(statement);
    let version: i64 = conn.query_row("PRAGMA main.user_version", [], |row| row.get(0))?;
    let sql_of = |kind: &str| -> Vec<&str> {
        schema
            .iter()
            .filter(|(k, _, _)| k == kind)
            .map(|(_, _, sql)| sql.as_str())
            .collect()
    };

    // Tables first and the rest after the rows, so triggers do not fire on the copied rows and
    // each index is built once.
    let copy = Connection::open(file)?;
    for sql in sql_of("table") {
        copy.execute_batch(sql)?;
    }
    copy.pragma_update(None, "user_version", version)?;
    drop(copy);

    let path = file.to_string_lossy();
    conn.execute("ATTACH DATABASE ?1 AS snapshot", [path.as_ref()])?;
    let copied = copy_rows(conn, &schema);
    let detached = conn.execute_batch("DETACH DATABASE snapshot");
    copied?;
    detached?;

    let copy = Connection::open(file)?;
    for kind in ["index", "trigger", "view"] {
        for sql in sql_of(kind) {
            copy.execute_batch(sql)?;
        }
    }
    Ok(())
}

fn copy_rows(conn: &Connection, schema: &[(String, String, String)]) -> Result<()> {
    conn.execute_batch("BEGIN")?;
    let copied = (|| -> Result<()> {
        for (_, table, _) in schema
            .iter()
            .filter(|(kind, name, _)| kind == "table" && !LEFT_OUT.contains(&name.as_str()))
        {
            let table = quoted(table);
            conn.execute(
                &format!("INSERT INTO snapshot.{table} SELECT * FROM main.{table}"),
                [],
            )?;
        }
        let sequence: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM main.sqlite_master WHERE name = 'sqlite_sequence')",
            [],
            |row| row.get(0),
        )?;
        if sequence {
            // Keeps new row IDs above every ID used before, in left-out tables too.
            conn.execute(
                "INSERT INTO snapshot.sqlite_sequence SELECT * FROM main.sqlite_sequence",
                [],
            )?;
        }
        Ok(())
    })();
    match copied {
        Ok(()) => conn.execute_batch("COMMIT")?,
        Err(_) => {
            let _ = conn.execute_batch("ROLLBACK");
        }
    }
    copied
}

#[cfg(test)]
#[path = "snapshot_copy_tests.rs"]
mod tests;
