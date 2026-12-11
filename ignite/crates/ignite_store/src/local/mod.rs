//! A daemon's local database. A restarted daemon reads its state from here, so a restart loses
//! nothing.

pub mod activity;
pub mod build_growth;
pub mod builds;
pub mod cli_probes;
pub mod cli_slots;
pub mod cli_verb_results;
pub mod express_passes;
pub mod gate_memory;
pub mod grants;
pub mod handle_stops;
pub mod handles;
pub mod listings;
pub mod outbox;
pub mod passes;
pub mod plan_usage;
pub mod pool;
pub mod results;
pub mod rows;
pub mod shown;
pub mod tip_state;
pub mod trees;
pub mod verdicts;

use std::path::Path;

use rusqlite::Connection;

use crate::Result;
use crate::migrate::{self, Migration};

/// The local schema, oldest step first. A later change appends a step; it never edits one. A
/// step that is not purely additive carries a `-- breaking:` line (see `migrate`).
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("schema.sql"),
        code: None,
    },
    Migration {
        version: 2,
        sql: include_str!("schema_2.sql"),
        code: None,
    },
    Migration {
        version: 3,
        sql: include_str!("schema_3.sql"),
        code: None,
    },
    Migration {
        version: 4,
        sql: include_str!("schema_4.sql"),
        code: None,
    },
    Migration {
        version: 5,
        sql: include_str!("schema_5.sql"),
        code: None,
    },
    Migration {
        version: 6,
        sql: include_str!("schema_6.sql"),
        code: None,
    },
    Migration {
        version: 7,
        sql: include_str!("schema_7.sql"),
        code: None,
    },
    Migration {
        version: 8,
        sql: include_str!("schema_8.sql"),
        code: None,
    },
    Migration {
        version: 9,
        sql: include_str!("schema_9.sql"),
        code: None,
    },
    Migration {
        version: 10,
        sql: include_str!("schema_10.sql"),
        code: None,
    },
    Migration {
        version: 11,
        sql: include_str!("schema_11.sql"),
        code: None,
    },
    Migration {
        version: 12,
        sql: include_str!("schema_12.sql"),
        code: None,
    },
    Migration {
        version: 13,
        sql: include_str!("schema_13.sql"),
        code: None,
    },
    Migration {
        version: 14,
        sql: include_str!("schema_14.sql"),
        code: None,
    },
    Migration {
        version: 15,
        sql: include_str!("schema_15.sql"),
        code: None,
    },
    Migration {
        version: 16,
        sql: include_str!("schema_16.sql"),
        code: None,
    },
    Migration {
        version: 17,
        sql: include_str!("schema_17.sql"),
        code: None,
    },
    Migration {
        version: 18,
        sql: include_str!("schema_18.sql"),
        code: None,
    },
    Migration {
        version: 19,
        sql: include_str!("schema_19.sql"),
        code: None,
    },
    Migration {
        version: 20,
        sql: include_str!("schema_20.sql"),
        code: None,
    },
    Migration {
        version: 21,
        sql: include_str!("schema_21.sql"),
        code: None,
    },
    Migration {
        version: 22,
        sql: include_str!("schema_22.sql"),
        code: None,
    },
    Migration {
        version: 23,
        sql: include_str!("schema_23.sql"),
        code: None,
    },
    Migration {
        version: 24,
        sql: include_str!("schema_24.sql"),
        code: None,
    },
    Migration {
        version: 25,
        sql: include_str!("schema_25.sql"),
        code: None,
    },
    Migration {
        version: 26,
        sql: include_str!("schema_26.sql"),
        code: None,
    },
    Migration {
        version: 27,
        sql: include_str!("schema_27.sql"),
        code: None,
    },
    Migration {
        version: 28,
        sql: include_str!("schema_28.sql"),
        code: None,
    },
    Migration {
        version: 29,
        sql: include_str!("schema_29.sql"),
        code: None,
    },
    Migration {
        version: 30,
        sql: include_str!("schema_30.sql"),
        code: None,
    },
    Migration {
        version: 31,
        sql: include_str!("schema_31.sql"),
        code: None,
    },
    Migration {
        version: 32,
        sql: include_str!("schema_32.sql"),
        code: None,
    },
];

/// The size, in bytes, the daemon's write-ahead log is cut back to after a checkpoint.
pub const JOURNAL_SIZE_LIMIT: i64 = 64 * 1024 * 1024;

/// The least free space, in bytes, for which [`compact_if_sparse`] rewrites `daemon.db` at
/// startup.
pub const COMPACT_MIN_FREE_BYTES: u64 = 512 * 1024 * 1024;

pub fn open(path: &Path) -> Result<Connection> {
    let conn = migrate::open(path, MIGRATIONS)?;
    conn.pragma_update(None, "journal_size_limit", JOURNAL_SIZE_LIMIT)?;
    Ok(conn)
}

/// Rewrites `daemon.db` with `VACUUM` when more than [`COMPACT_MIN_FREE_BYTES`] and more than
/// half of it are free pages, switching it to incremental auto-vacuum mode.
pub fn compact_if_sparse(conn: &Connection) -> Result<Option<crate::compaction::Compaction>> {
    crate::compaction::compact_if_sparse_above(conn, COMPACT_MIN_FREE_BYTES)
}

/// Opens the daemon's existing database for reading only, with no migration (see
/// [`migrate::open_read_only`]).
pub fn open_read_only(path: &Path) -> Result<Connection> {
    migrate::open_read_only(path)
}

pub fn open_in_memory() -> Result<Connection> {
    migrate::open_in_memory(MIGRATIONS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_structs_match_the_schema() {
        let conn = open_in_memory().unwrap();
        assert_eq!(migrate::version(&conn).unwrap(), MIGRATIONS.len() as u32);
        crate::test_support::assert_rows_match_schema(&conn, rows::TABLES);
    }

    #[test]
    fn every_migration_is_additive_unless_it_says_otherwise() {
        migrate::assert_additive_unless_breaking(MIGRATIONS);
        // Only the outbox rebuild and the rewrite of ticket IDs into capitals are breaking, so
        // a rollback to a release between them, or after the second, still opens.
        let breaking: Vec<u32> = MIGRATIONS
            .iter()
            .filter(|m| m.breaking())
            .map(|m| m.version)
            .collect();
        assert_eq!(breaking, [2, 13]);
    }

    #[test]
    fn upgrading_from_version_one_keeps_trees_and_unsent_entries() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate::apply(&mut conn, &MIGRATIONS[..1]).unwrap();
        conn.execute_batch(
            "INSERT INTO trees (id, path, kind) VALUES ('tree-01', '/trees/tree-01', 'ticket');
             INSERT INTO outbox (kind, body, at) VALUES ('record', '{}', 't1'), ('result', '{}', 't2');",
        )
        .unwrap();
        migrate::apply(&mut conn, MIGRATIONS).unwrap();
        let tree = trees::get(&conn, "tree-01").unwrap().unwrap();
        assert_eq!(tree.state, "free");
        let seqs: Vec<i64> = outbox::peek(&conn, 10)
            .unwrap()
            .iter()
            .map(|e| e.seq)
            .collect();
        assert_eq!(seqs, [1, 2]);
        assert_eq!(outbox::push(&conn, "record", "{}", "t3").unwrap(), 3);
    }

    #[test]
    fn legacy_plan_usage_is_kept_with_the_claude_provider() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate::apply(&mut conn, &MIGRATIONS[..22]).unwrap();
        conn.execute(
            "INSERT INTO plan_usage (at, machine, status, label, percent_used) \
             VALUES ('2026-11-20T12:00:00.000Z', 'm-1', 'ok', '5-hour', 15.0)",
            [],
        )
        .unwrap();
        migrate::apply(&mut conn, MIGRATIONS).unwrap();

        let rows = plan_usage::unposted(&conn).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].provider, "claude");
        assert_eq!(rows[0].percent_used, Some(15.0));
    }

    /// A database from before trees had owners keeps its trees, each with no owner.
    #[test]
    fn upgrading_to_owned_trees_keeps_every_tree() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate::apply(&mut conn, &MIGRATIONS[..6]).unwrap();
        conn.execute_batch(
            "INSERT INTO trees (id, path, kind, state, ticket) \
             VALUES ('landing-1', '/trees/landing-1', 'landing', 'landing', 'm:T.1');",
        )
        .unwrap();
        migrate::apply(&mut conn, MIGRATIONS).unwrap();
        let tree = trees::get(&conn, "landing-1").unwrap().unwrap();
        assert_eq!(
            (tree.state.as_str(), tree.ticket.as_deref(), tree.owner),
            ("landing", Some("m:T.1"), None)
        );
    }
}
