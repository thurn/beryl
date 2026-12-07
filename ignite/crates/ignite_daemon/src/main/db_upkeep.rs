//! Periodic maintenance of the daemon's local database (`daemon.db`): prunes expired cached
//! results, finished handles and stale check listings, returns freed pages to the filesystem,
//! and checkpoints the write-ahead log so the file and log stay bounded.

use std::thread;
use std::time::Duration;

use rusqlite::Connection;

use ignite_core::time::Timestamp;
use ignite_store::compaction;
use ignite_store::local::{handles, listings, results};

use super::assemble::Base;
use super::loops::Parts;

/// Rewrites `daemon.db` with `VACUUM` at startup when it is mostly free pages, switching it to
/// incremental auto-vacuum mode. Must be called before any other connection opens `daemon.db`.
pub(super) fn compact_at_startup(base: &Base) -> ignite_core::traits::Result<()> {
    let db = base.open()?;
    match ignite_store::local::compact_if_sparse(&db) {
        Ok(Some(done)) => eprintln!(
            "ignite: compacted daemon.db from {} to {} bytes",
            done.before, done.after
        ),
        Ok(None) => {}
        Err(error) => eprintln!("ignite: could not compact daemon.db: {error}"),
    }
    Ok(())
}

/// How often local database maintenance runs.
pub const UPKEEP_EVERY: Duration = Duration::from_secs(60);
/// How long maintenance may go without finishing a round before `ignite doctor` calls it stuck.
const UPKEEP_STALLS_AFTER: Duration = Duration::from_mins(30);

/// How many rows one pass of [`run_pass`] deleted from each bounded table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub results: u64,
    pub handles: u64,
    pub listings: u64,
}

/// Runs one maintenance pass over `daemon.db`: prunes `results`, `handles` and `listings`,
/// releases up to 16 MiB of free pages via `PRAGMA incremental_vacuum`, and truncates the
/// write-ahead log when no reader holds an old snapshot. Every step runs even if an earlier one
/// fails, so a transient lock on one step does not skip the rest.
pub fn run_pass(conn: &Connection, now: Timestamp) -> std::result::Result<Report, String> {
    let mut report = Report::default();
    let mut errors = Vec::new();
    match results::prune(conn, now) {
        Ok(deleted) => report.results = deleted,
        Err(error) => errors.push(format!("results::prune: {error}")),
    }
    match handles::prune(conn, now) {
        Ok(deleted) => report.handles = deleted,
        Err(error) => errors.push(format!("handles::prune: {error}")),
    }
    match listings::prune(conn, now) {
        Ok(deleted) => report.listings = deleted,
        Err(error) => errors.push(format!("listings::prune: {error}")),
    }
    if let Err(error) = compaction::release_free_pages(conn) {
        errors.push(format!("release_free_pages: {error}"));
    }
    if let Err(error) = compaction::checkpoint_truncate(conn) {
        errors.push(format!("checkpoint_truncate: {error}"));
    }
    if errors.is_empty() {
        Ok(report)
    } else {
        Err(errors.join("; "))
    }
}

impl Parts {
    /// Periodically prunes bounded tables in `daemon.db` and reclaims freed space.
    pub(super) fn spawn_db_upkeep(&self) {
        let clock = self.ctx.clock.clone();
        let path = self.home.root.join("daemon.db");
        self.start_loop("ignite-db-upkeep", UPKEEP_STALLS_AFTER, move |ticker| {
            let mut db: Option<Connection> = None;
            loop {
                thread::sleep(UPKEEP_EVERY);
                ticker.round(|| {
                    if db.is_none() {
                        db = Some(
                            ignite_store::local::open(&path)
                                .map_err(|error| format!("daemon.db not opened: {error}"))?,
                        );
                    }
                    let Some(conn) = db.as_ref() else {
                        unreachable!("opened above")
                    };
                    if let Err(error) = run_pass(conn, clock.now()) {
                        eprintln!("ignite: local database upkeep: {error}");
                        return Err(format!("local database upkeep: {error}"));
                    }
                    Ok(())
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ignite_store::local::rows;

    fn temp_db(name: &str) -> (std::path::PathBuf, Connection) {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-db-upkeep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = ignite_store::local::open(&dir.join("daemon.db")).unwrap();
        (dir, conn)
    }

    #[test]
    fn run_pass_prunes_bounded_tables_and_reclaims_free_pages() {
        let (dir, conn) = temp_db("prune");
        let start: Timestamp = "2026-11-10T00:00:00.000Z".parse().unwrap();
        let old = start.to_string();
        let fresh = start.plus_seconds(7.0 * 86_400.0).to_string();

        // Results: one expired with a large output payload, one fresh.
        results::put(
            &conn,
            &rows::CachedResult {
                check_name: "unit:a".to_owned(),
                hash: "h-old".to_owned(),
                platform: String::new(),
                outcome: "pass".to_owned(),
                record: None,
                at: old.clone(),
                output: Some("x".repeat(64 * 1024)),
                machine: Some("m-1".to_owned()),
            },
        )
        .unwrap();
        results::put(
            &conn,
            &rows::CachedResult {
                check_name: "unit:a".to_owned(),
                hash: "h-fresh".to_owned(),
                platform: String::new(),
                outcome: "pass".to_owned(),
                record: None,
                at: fresh.clone(),
                output: Some("ok".to_owned()),
                machine: Some("m-1".to_owned()),
            },
        )
        .unwrap();

        // Handles: one expired finished, one running.
        handles::upsert(
            &conn,
            &rows::Handle {
                id: "L-99".to_owned(),
                verb: "land".to_owned(),
                session: None,
                tree: None,
                state: "done".to_owned(),
                exit: Some(0),
                reply: Some("y".repeat(64 * 1024)),
                started_at: old.clone(),
                finished_at: Some(old.clone()),
                pid: None,
                executable: None,
                protocol: None,
            },
        )
        .unwrap();
        handles::upsert(
            &conn,
            &rows::Handle {
                id: "L-10".to_owned(),
                verb: "land".to_owned(),
                session: None,
                tree: None,
                state: "running".to_owned(),
                exit: None,
                reply: None,
                started_at: old.clone(),
                finished_at: None,
                pid: None,
                executable: None,
                protocol: None,
            },
        )
        .unwrap();

        // Listings: one expired retired family, one fresh family.
        listings::put(&conn, "retired", "r0", &"z".repeat(64 * 1024), &old).unwrap();
        listings::put(&conn, "active", "a0", "[]", &fresh).unwrap();

        let now = start.plus_seconds(8.0 * 86_400.0);
        let report = run_pass(&conn, now).unwrap();
        assert_eq!(
            report,
            Report {
                results: 1,
                handles: 1,
                listings: 1,
            }
        );
        assert!(
            results::get(&conn, "unit:a", "h-old", "")
                .unwrap()
                .is_none()
        );
        assert!(
            results::get(&conn, "unit:a", "h-fresh", "")
                .unwrap()
                .is_some()
        );
        assert!(handles::get(&conn, "L-99").unwrap().is_none());
        assert!(handles::get(&conn, "L-10").unwrap().is_some());
        assert_eq!(handles::highest_number(&conn).unwrap(), 99);
        assert!(listings::get(&conn, "retired", "r0").unwrap().is_none());
        assert!(listings::get(&conn, "active", "a0").unwrap().is_some());

        let freelist: i64 = conn
            .query_row("PRAGMA freelist_count", [], |row| row.get(0))
            .unwrap();
        assert_eq!(freelist, 0, "incremental vacuum released the freed pages");
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
