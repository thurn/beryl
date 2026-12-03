use std::path::PathBuf;

use rusqlite::{Connection, TransactionBehavior, params};

use ignite_core::protocol::tickets::TicketType;
use ignite_core::traits::Clock as _;
use ignite_store::hub;

use super::{LEFT_OUT, kept_bytes, write};
use crate::upkeep::tests::{apply, create, start};

fn fresh(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-snapshot-copy-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(conn: &Connection) -> Vec<(String, String)> {
    let mut statement = conn
        .prepare("SELECT type, name FROM sqlite_master ORDER BY type, name")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
        row.get(0)
    })
    .unwrap()
}

/// Fills the result cache with `n` rows of about a kilobyte each.
fn fill_results(conn: &Connection, n: usize) {
    let output = "x".repeat(1_000);
    for i in 0..n {
        conn.execute(
            "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at,
               last_lookup, output)
             VALUES ('rust:a', ?1, '', 'pass', 'm-1', 1, 't', 't', ?2)",
            params![format!("{i:064x}"), output],
        )
        .unwrap();
    }
}

/// A snapshot keeps the tickets and the whole schema, leaves the caches empty, and opens as a
/// hub database with nothing left to migrate.
#[test]
fn a_snapshot_keeps_tickets_and_schema_and_leaves_the_caches_empty() {
    let clock = start();
    let mut conn = hub::open_in_memory().unwrap();
    apply(
        &mut conn,
        vec![create("Kept", TicketType::Task, None, &[])],
        clock.now(),
    );
    fill_results(&conn, 3);
    let dir = fresh("schema");
    let file = dir.join("hub.sqlite");

    write(&conn, &file).unwrap();

    let copy = Connection::open(&file).unwrap();
    assert_eq!(names(&copy), names(&conn));
    assert_eq!(count(&copy, "tickets"), 1);
    assert_eq!(count(&copy, "feed"), count(&conn, "feed"));
    for table in LEFT_OUT {
        assert_eq!(count(&copy, table), 0, "{table}");
    }
    let integrity: String = copy
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    drop(copy);
    let reopened = hub::open(&file).unwrap();
    assert_eq!(count(&reopened, "tickets"), 1);
    drop(reopened);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The space a snapshot needs counts only the tables it keeps.
#[test]
fn the_estimate_leaves_out_the_caches() {
    let conn = hub::open_in_memory().unwrap();
    let before = kept_bytes(&conn).unwrap();
    fill_results(&conn, 2_000);
    assert_eq!(kept_bytes(&conn).unwrap(), before);
}

/// Copying reads the live database and writes only the snapshot, so it goes ahead while another
/// connection holds the hub's write lock.
#[test]
fn a_snapshot_is_written_while_another_connection_holds_the_write_lock() {
    let dir = fresh("lock");
    let live = dir.join("hub.db");
    let mut writer = hub::open(&live).unwrap();
    let reader = hub::open(&live).unwrap();
    reader.busy_timeout(std::time::Duration::ZERO).unwrap();
    let held = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    write(&reader, &dir.join("hub.sqlite")).unwrap();
    drop(held);
    drop((writer, reader));
    let _ = std::fs::remove_dir_all(&dir);
}
