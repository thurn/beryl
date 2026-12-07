//! Giving the space of deleted rows back to the filesystem.
//!
//! SQLite keeps the pages that deleted rows freed in the file, on its free list, and reuses
//! them for later writes; the file never shrinks unless the database says otherwise. Databases
//! created with `auto_vacuum = NONE` stay at their largest size even after upkeep deletes most
//! of their caches and measurements.
//!
//! - At startup, before anything else opens the file, [`compact_if_sparse`] (or
//!   [`compact_if_sparse_above`]) rewrites a file that is mostly free pages with `VACUUM`,
//!   switching it to `auto_vacuum = INCREMENTAL` on the way.
//! - Each upkeep pass then runs [`release_free_pages`], which gives up to 16 MiB of free pages
//!   back to the filesystem in one short write, and [`checkpoint_truncate`] to keep the
//!   write-ahead log bounded.
//! - `hub::open` and `local::open` set `journal_size_limit`, so the write-ahead log shrinks back
//!   after a checkpoint instead of staying at the largest size it ever reached.

use rusqlite::Connection;

use crate::Result;

/// `PRAGMA auto_vacuum` for a database that keeps its free pages until
/// `PRAGMA incremental_vacuum` gives them back.
pub const INCREMENTAL: i64 = 2;

/// The least free space, in bytes, for which [`compact_if_sparse`] rewrites the hub's file.
/// Below it the startup pause is not worth the space.
pub const MIN_FREE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The most free pages one [`release_free_pages`] gives back: 16 MiB at 4 KiB pages, so the
/// write lock is held for milliseconds.
pub const RELEASE_PAGES: u32 = 4096;

/// What [`compact_if_sparse`] did: the file's size in bytes before and after the rewrite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compaction {
    pub before: u64,
    pub after: u64,
}

fn pragma(conn: &Connection, name: &str) -> Result<u64> {
    let value: i64 = conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?;
    Ok(u64::try_from(value).unwrap_or(0))
}

/// The database's size in bytes and the bytes on its free list.
fn sizes(conn: &Connection) -> Result<(u64, u64)> {
    let page = pragma(conn, "page_size")?;
    Ok((
        pragma(conn, "page_count")? * page,
        pragma(conn, "freelist_count")? * page,
    ))
}

/// Rewrites the database with `VACUUM` when more than [`MIN_FREE_BYTES`] and more than half of
/// it are free pages, setting `auto_vacuum = INCREMENTAL` first so the rewrite takes it on, then
/// truncates the write-ahead log. Returns `None` when the file was left alone.
///
/// `conn` must be the only connection doing anything: `VACUUM` needs the database to itself.
pub fn compact_if_sparse(conn: &Connection) -> Result<Option<Compaction>> {
    compact_if_sparse_above(conn, MIN_FREE_BYTES)
}

/// [`compact_if_sparse`] with a caller-chosen minimum free-space threshold `min_free` in bytes.
pub fn compact_if_sparse_above(conn: &Connection, min_free: u64) -> Result<Option<Compaction>> {
    let (before, free) = sizes(conn)?;
    if free <= min_free || free <= before / 2 {
        return Ok(None);
    }
    conn.execute_batch(&format!("PRAGMA auto_vacuum = {INCREMENTAL}; VACUUM;"))?;
    // `VACUUM` in write-ahead mode writes the new pages to the log; the checkpoint copies them
    // into the file, truncates the file to them, and empties the log.
    checkpoint_truncate(conn)?;
    let (after, _) = sizes(conn)?;
    Ok(Some(Compaction { before, after }))
}

/// Gives up to [`RELEASE_PAGES`] free pages back to the filesystem. Does nothing on a database
/// that is not in incremental auto-vacuum mode, such as one [`compact_if_sparse`] has not yet
/// rewritten.
pub fn release_free_pages(conn: &Connection) -> Result<()> {
    // `PRAGMA incremental_vacuum(N)` frees one page per stepped row; `execute_batch` only steps
    // once, so drain every row to release up to `RELEASE_PAGES`.
    let mut statement = conn.prepare(&format!("PRAGMA incremental_vacuum({RELEASE_PAGES})"))?;
    let mut rows = statement.query([])?;
    while rows.next()?.is_some() {}
    Ok(())
}

/// Checkpoints the write-ahead log and truncates it when no reader holds an old snapshot.
pub fn checkpoint_truncate(conn: &Connection) -> Result<()> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub;

    fn file_database(name: &str) -> (std::path::PathBuf, Connection) {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-compaction-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        // A database from before Ignite set `auto_vacuum`, as existing machines' files are.
        let old = Connection::open(&path).unwrap();
        old.execute_batch("PRAGMA auto_vacuum = NONE; CREATE TABLE early (x INTEGER);")
            .unwrap();
        drop(old);
        let conn = hub::open(&path).unwrap();
        (dir, conn)
    }

    fn fill(conn: &Connection, rows: u32) {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS filler (body BLOB)")
            .unwrap();
        let mut insert = conn
            .prepare("INSERT INTO filler (body) VALUES (zeroblob(4000))")
            .unwrap();
        for _ in 0..rows {
            insert.execute([]).unwrap();
        }
    }

    fn file_bytes(path: &std::path::Path) -> u64 {
        std::fs::metadata(path).unwrap().len()
    }

    #[test]
    fn a_mostly_free_file_is_rewritten_in_incremental_mode_and_shrinks() {
        let (dir, conn) = file_database("sparse");
        let path = dir.join("hub.db");
        fill(&conn, 2_000);
        conn.execute("DELETE FROM filler", []).unwrap();
        checkpoint_truncate(&conn).unwrap();
        assert_eq!(pragma(&conn, "auto_vacuum").unwrap(), 0);
        let before = file_bytes(&path);

        let done = compact_if_sparse_above(&conn, 1024 * 1024)
            .unwrap()
            .unwrap();

        assert_eq!(pragma(&conn, "auto_vacuum").unwrap(), INCREMENTAL as u64);
        assert_eq!(done.before, before);
        assert!(done.after < before / 4, "{done:?}");
        assert_eq!(file_bytes(&path), done.after);
        // From now on upkeep's release gives freed pages back.
        fill(&conn, 1_000);
        conn.execute("DELETE FROM filler", []).unwrap();
        let free = pragma(&conn, "freelist_count").unwrap();
        assert!(free > 100, "expected many freed pages, got {free}");
        release_free_pages(&conn).unwrap();
        assert_eq!(pragma(&conn, "freelist_count").unwrap(), 0);
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_below_either_threshold_is_left_alone() {
        let (dir, conn) = file_database("dense");
        fill(&conn, 2_000);
        // Under half the file free, though over the byte threshold.
        conn.execute("DELETE FROM filler WHERE rowid % 4 = 0", [])
            .unwrap();
        assert_eq!(compact_if_sparse_above(&conn, 1024 * 1024).unwrap(), None);
        // Most of the file free, but under the byte threshold.
        conn.execute("DELETE FROM filler", []).unwrap();
        assert_eq!(compact_if_sparse(&conn).unwrap(), None);
        assert_eq!(pragma(&conn, "auto_vacuum").unwrap(), 0);
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
