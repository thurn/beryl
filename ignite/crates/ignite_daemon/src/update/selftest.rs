//! Checking a new release before the daemon restarts into it.
//!
//! A release that fails at start is otherwise noticed only after it has crash-looped (see
//! `rollback`), and each of those starts cuts running work. `ignite internal selftest`, run by
//! the new executable itself, does what the start of a daemon would do first, against the live
//! state but without changing it:
//!
//! - parses `ignite.toml` and every check manifest in the main checkout, as `Daemon::start`
//!   does, and finds this machine's table in `ignite.toml`;
//! - copies `daemon.db`'s schema, metadata, CLI tables and a sample of the remaining state tables
//!   into an in-memory database (omitting the multi-gigabyte cache and history tables so the
//!   selftest uses no temporary disk space) and applies the new executable's migrations to the
//!   copy, so a migration that fails on this machine's data, or a database that is newer than the
//!   build, shows up here;
//! - reads every row of the CLI tables (`cli_slots`, `cli_turns`, `cli_messages`, `cli_holds`,
//!   `cli_landed`) in the migrated copy through the build's own row types, so a build that cannot
//!   decode what an older build wrote is rejected before a restart strands every running worker;
//! - prints the host protocol versions the build serves.
//!
//! It exits 0 when everything works, and otherwise 1 with the reason on standard error. The
//! daemon runs it through a launcher ([`SupervisedSelftest`], on the express cores where the
//! machine has them) before pointing `bin/current` at the build; a failure records the commit
//! as rejected and is reported to the justiciar (see `main/selfupdate.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignite_core::protocol::Class;
use ignite_core::traits::{CommandSpec, Error, Launcher, Result};

use super::{Home, tail};

/// The versions of the host protocol this build serves.
pub const HOST_PROTOCOL_VERSIONS: &[u32] = &[1, 2];

/// A selftest that takes longer than this is ended and counts as a failure.
pub const HANG_LIMIT_S: u64 = 10 * 60;

/// Runs the selftest of a stored executable.
pub trait Selftest: Send + Sync {
    /// `Ok` with what the selftest printed, or `Err` with why the build must not be used.
    fn run(&self, executable: &Path) -> Result<String>;
}

/// Runs `<executable> internal selftest` as a command of the daemon's launcher, in the main
/// checkout, so the scheduler accounts for it and a supervisor owns the process.
pub struct SupervisedSelftest {
    pub launcher: Arc<dyn Launcher>,
    pub repo: PathBuf,
}

impl Selftest for SupervisedSelftest {
    fn run(&self, executable: &Path) -> Result<String> {
        let result = self.launcher.run(&CommandSpec {
            args: vec![
                executable.display().to_string(),
                "internal".to_owned(),
                "selftest".to_owned(),
            ],
            cwd: self.repo.clone(),
            env: Vec::new(),
            class: Class::Agent,
            cores: 1,
            resources: Vec::new(),
            grows: false,
            tree: None,
            ticket: None,
            hang_limit_s: Some(HANG_LIMIT_S),
            reserve: None,
        });
        let text = std::fs::read_to_string(&result.output).unwrap_or_default();
        if result.hung {
            return Err(Error::Io(format!(
                "the selftest ran longer than {HANG_LIMIT_S} seconds and was ended:\n{}",
                tail(&text)
            )));
        }
        if result.exit != Some(0) {
            return Err(Error::Io(format!(
                "the selftest failed ({}):\n{}",
                result
                    .exit
                    .map_or_else(|| "ended by a signal".to_owned(), |c| format!("exit {c}")),
                tail(&text)
            )));
        }
        Ok(text)
    }
}

/// The hidden `ignite internal selftest` subcommand for the checkout around `cwd` (or the one
/// `ignite install` recorded). Returns the exit code.
pub fn command(cwd: &Path) -> i32 {
    let home = Home::from_env();
    let repo = crate::main::checkout(cwd, &home);
    match check(&repo, &home) {
        Ok(()) => {
            let versions: Vec<String> = HOST_PROTOCOL_VERSIONS
                .iter()
                .map(ToString::to_string)
                .collect();
            println!("host protocol versions: {}", versions.join(" "));
            println!("selftest passed");
            0
        }
        Err(reason) => {
            eprintln!("ignite selftest: {reason}");
            1
        }
    }
}

/// What a starting daemon would read, without starting one.
fn check(repo: &Path, home: &Home) -> std::result::Result<(), String> {
    let config = crate::main::read_config(repo).map_err(|e| e.to_string())?;
    crate::main::read_manifest(repo, &config)?;
    migrate_a_copy(&home.root.join("daemon.db"))
}

/// Tables whose rows are copied in full into the in-memory selftest database: `meta` holds
/// `schema_version` and `min_reader_version`, and the five CLI tables are decoded row by row by
/// [`ignite_store::local::cli_slots::verify_decodable`].
const FULL_COPY_TABLES: &[&str] = &[
    "meta",
    "cli_slots",
    "cli_turns",
    "cli_messages",
    "cli_holds",
    "cli_landed",
];

/// Large cache and history tables whose schema is copied into the in-memory selftest database
/// without their rows. On long-lived machines these tables reach gigabytes, which caused
/// `VACUUM INTO` in a temporary folder to fail with `database or disk is full`.
const OMITTED_DATA_TABLES: &[&str] = &["results", "handles", "listings", "check_sightings"];

/// Maximum number of rows copied from any table outside [`FULL_COPY_TABLES`] and
/// [`OMITTED_DATA_TABLES`], so a new table that grows large cannot exhaust memory during selftest.
const OTHER_TABLE_ROW_LIMIT: usize = 1_000;

/// Applies this build's migrations to an in-memory copy of the database at `live`, which is not
/// changed. Reading `live` inside a read-only transaction produces a consistent snapshot while
/// the daemon writes to the live file, including what is still in its write-ahead log, without
/// writing to temporary disk space. A machine with no database yet migrates a new in-memory one.
fn migrate_a_copy(live: &Path) -> std::result::Result<(), String> {
    let conn = if live.is_file() {
        let mut copy =
            copy_to_memory(live).map_err(|e| format!("cannot copy {}: {e}", live.display()))?;
        ignite_store::migrate::apply(&mut copy, ignite_store::local::MIGRATIONS)
            .map_err(|e| format!("the migrations fail on a copy of {}: {e}", live.display()))?;
        copy
    } else {
        ignite_store::local::open_in_memory()
            .map_err(|e| format!("the migrations fail on a copy of {}: {e}", live.display()))?
    };
    ignite_store::local::cli_slots::verify_decodable(&conn)
        .map_err(|e| format!("the CLI tables of a copy of {}: {e}", live.display()))
}

/// Copies the schema and bounded rows of `live` into a fresh in-memory SQLite database.
fn copy_to_memory(live: &Path) -> std::result::Result<rusqlite::Connection, rusqlite::Error> {
    let mut source = rusqlite::Connection::open_with_flags(
        live,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    source.busy_timeout(std::time::Duration::from_secs(30))?;
    let source_tx = source.transaction_with_behavior(rusqlite::TransactionBehavior::Deferred)?;

    let mut ddl_stmt = source_tx.prepare(
        "SELECT type, name, sql FROM sqlite_master \
         WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' \
         ORDER BY CASE type \
             WHEN 'table' THEN 0 \
             WHEN 'index' THEN 1 \
             WHEN 'trigger' THEN 2 \
             WHEN 'view' THEN 3 \
             ELSE 4 \
         END, name",
    )?;
    let mut tables = Vec::new();
    let mut other_ddl = Vec::new();
    let mut ddl_rows = ddl_stmt.query([])?;
    while let Some(row) = ddl_rows.next()? {
        let kind: String = row.get(0)?;
        let name: String = row.get(1)?;
        let sql: String = row.get(2)?;
        if kind == "table" {
            tables.push((name, sql));
        } else {
            other_ddl.push(sql);
        }
    }
    drop(ddl_rows);
    drop(ddl_stmt);

    let mut copy = rusqlite::Connection::open_in_memory()?;
    for (_, sql) in &tables {
        copy.execute_batch(sql)?;
    }

    let copy_tx = copy.transaction()?;
    for (name, _) in &tables {
        if OMITTED_DATA_TABLES.contains(&name.as_str()) {
            continue;
        }
        let limit = if FULL_COPY_TABLES.contains(&name.as_str()) {
            None
        } else {
            Some(OTHER_TABLE_ROW_LIMIT)
        };
        copy_table_rows(&source_tx, &copy_tx, name, limit)?;
    }
    copy_tx.commit()?;

    for sql in &other_ddl {
        copy.execute_batch(sql)?;
    }
    drop(source_tx);
    Ok(copy)
}

fn copy_table_rows(
    source: &rusqlite::Connection,
    dest: &rusqlite::Connection,
    table: &str,
    limit: Option<usize>,
) -> std::result::Result<(), rusqlite::Error> {
    let quoted = format!("\"{}\"", table.replace('"', "\"\""));
    let select_sql = match limit {
        Some(n) => format!("SELECT * FROM {quoted} LIMIT {n}"),
        None => format!("SELECT * FROM {quoted}"),
    };
    let mut select = source.prepare(&select_sql)?;
    let column_count = select.column_count();
    if column_count == 0 {
        return Ok(());
    }
    let placeholders = (1..=column_count)
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let insert_sql = format!("INSERT INTO {quoted} VALUES ({placeholders})");
    let mut insert = dest.prepare(&insert_sql)?;
    let mut values = Vec::with_capacity(column_count);
    let mut rows = select.query([])?;
    while let Some(row) = rows.next()? {
        values.clear();
        for i in 0..column_count {
            values.push(row.get::<_, rusqlite::types::Value>(i)?);
        }
        insert.execute(rusqlite::params_from_iter(values.iter()))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "selftest_tests.rs"]
mod tests;
