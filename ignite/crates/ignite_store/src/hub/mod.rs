//! The hub's shared database. Each submodule owns the queries over its tables.

pub mod action_runs;
pub mod attachments;
pub mod batch;
pub mod capacity;
pub mod capital_ids;
pub mod check_renames;
pub mod check_run_days;
pub mod check_state;
pub mod checks;
pub mod cloud_launches;
pub mod cloud_tokens;
pub use crate::compaction;
pub mod cycles;
pub mod edges;
pub mod efficiency;
pub mod emergency;
pub mod feed;
pub mod filer_deps;
pub mod findings;
pub mod fix_outcomes;
pub mod flaky_triage;
pub mod fleet;
pub mod fleet_settings;
#[cfg(test)]
mod landing_recovery_tests;
pub mod leases;
pub mod listings;
pub mod machine_asks;
pub mod machine_replacement;
pub mod machine_snapshots;
pub mod machine_speeds;
pub mod meta;
#[cfg(test)]
mod metadata_history_tests;
pub mod metrics;
pub mod pins;
pub mod placement_deferrals;
pub mod provider_usage;
pub mod rates;
pub mod records;
pub mod rejected;
pub mod releases;
pub mod renumber;
pub mod results;
pub mod retirements;
mod routing_migrations;
pub mod rows;
pub mod schedules;
pub mod session_titles;
pub mod shed;
pub mod startups;
pub mod ticket_spend;
pub mod tickets;
mod tip_candidate;
pub mod tip_coverage;
pub mod tip_misses;
pub mod tip_rounds;
pub mod tip_streaks;
pub mod tips;
pub mod tokens;
pub mod transcripts;
pub mod verdicts;
pub mod write_queue;

use std::path::Path;

use rusqlite::Connection;

use crate::Result;
use crate::migrate::{self, Migration};

/// The hub's schema, oldest step first. A later change appends a step; it never edits one. A
/// step that is not purely additive carries a `-- breaking:` line (see `migrate`).
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("schema.sql"),
        code: None,
    },
    Migration {
        version: 2,
        sql: include_str!("schema_metrics.sql"),
        code: None,
    },
    Migration {
        version: 3,
        sql: include_str!("feed.sql"),
        code: None,
    },
    Migration {
        version: 4,
        sql: include_str!("workers_command.sql"),
        code: None,
    },
    Migration {
        version: 5,
        sql: include_str!("dispatch_rules.sql"),
        code: None,
    },
    Migration {
        version: 6,
        sql: include_str!("flaky_details.sql"),
        code: None,
    },
    Migration {
        version: 7,
        sql: include_str!("rejected_commands.sql"),
        code: None,
    },
    Migration {
        version: 8,
        sql: include_str!("check_state_changes.sql"),
        code: None,
    },
    Migration {
        version: 9,
        sql: include_str!("listings.sql"),
        code: None,
    },
    Migration {
        version: 10,
        sql: include_str!("tip_rounds.sql"),
        code: None,
    },
    Migration {
        version: 11,
        sql: include_str!("two_budgets.sql"),
        code: None,
    },
    Migration {
        version: 12,
        sql: include_str!("capital_ids.sql"),
        code: Some(capital_ids::rewrite_text),
    },
    Migration {
        version: 13,
        sql: include_str!("session_titles.sql"),
        code: None,
    },
    Migration {
        version: 14,
        sql: include_str!("owners.sql"),
        code: Some(routing_migrations::retire_labels),
    },
    Migration {
        version: 15,
        sql: include_str!("ticket_spend.sql"),
        code: None,
    },
    Migration {
        version: 16,
        sql: include_str!("schedules.sql"),
        code: None,
    },
    Migration {
        version: 17,
        sql: include_str!("tip_misses.sql"),
        code: None,
    },
    Migration {
        version: 18,
        sql: include_str!("listing_alone.sql"),
        code: None,
    },
    Migration {
        version: 19,
        sql: include_str!("hierarchical_ids.sql"),
        code: Some(renumber::renumber_all),
    },
    Migration {
        version: 20,
        sql: include_str!("workers_state_since.sql"),
        code: None,
    },
    Migration {
        version: 21,
        sql: include_str!("verdicts.sql"),
        code: None,
    },
    Migration {
        version: 22,
        sql: include_str!("metrics_kinds.sql"),
        code: Some(metrics::prune_and_fill_kinds),
    },
    Migration {
        version: 23,
        sql: include_str!("metrics_indexes.sql"),
        code: None,
    },
    Migration {
        version: 24,
        sql: include_str!("ticket_releases.sql"),
        code: None,
    },
    Migration {
        version: 25,
        sql: include_str!("transcripts.sql"),
        code: None,
    },
    Migration {
        version: 26,
        sql: include_str!("transcript_calls.sql"),
        code: None,
    },
    Migration {
        version: 27,
        sql: include_str!("attachments.sql"),
        code: None,
    },
    Migration {
        version: 28,
        sql: include_str!("transcripts_by_ticket.sql"),
        code: None,
    },
    Migration {
        version: 29,
        sql: include_str!("transcript_sessions.sql"),
        code: None,
    },
    Migration {
        version: 30,
        sql: include_str!("machine_cli_apps.sql"),
        code: None,
    },
    Migration {
        version: 31,
        sql: include_str!("reservation_landings.sql"),
        code: None,
    },
    Migration {
        version: 32,
        sql: include_str!("fleet_settings.sql"),
        code: None,
    },
    Migration {
        version: 33,
        sql: include_str!("machine_asks.sql"),
        code: None,
    },
    Migration {
        version: 34,
        sql: "",
        code: Some(routing_migrations::owners_to_pins),
    },
    Migration {
        version: 35,
        sql: include_str!("reservation_providers.sql"),
        code: None,
    },
    Migration {
        version: 36,
        sql: include_str!("regression_verification.sql"),
        code: None,
    },
    Migration {
        version: 37,
        sql: include_str!("fix_outcomes.sql"),
        code: None,
    },
    Migration {
        version: 38,
        sql: include_str!("tip_failure.sql"),
        code: None,
    },
    Migration {
        version: 39,
        sql: include_str!("reservation_master_blocker.sql"),
        code: None,
    },
    Migration {
        version: 40,
        sql: include_str!("invalid_checks.sql"),
        code: None,
    },
    Migration {
        version: 41,
        sql: include_str!("machine_snapshots.sql"),
        code: None,
    },
    Migration {
        version: 42,
        sql: include_str!("work_estimates.sql"),
        code: None,
    },
    Migration {
        version: 43,
        sql: "ALTER TABLE machine_snapshots ADD COLUMN capacity TEXT;",
        code: None,
    },
    Migration {
        version: 44,
        sql: "ALTER TABLE machine_asks ADD COLUMN no_ticket_reason TEXT;",
        code: None,
    },
    Migration {
        version: 45,
        sql: include_str!("tree_volumes.sql"),
        code: None,
    },
    Migration {
        version: 46,
        sql: "ALTER TABLE tickets ADD COLUMN allocation INTEGER;",
        code: Some(tickets::backfill_allocation),
    },
    Migration {
        version: 47,
        sql: "",
        code: Some(fleet_settings::migrate_disk_cap),
    },
    Migration {
        version: 48,
        sql: "ALTER TABLE machine_snapshots ADD COLUMN last_disk_cleanup_at TEXT;",
        code: None,
    },
    Migration {
        version: 49,
        sql: "ALTER TABLE machine_snapshots ADD COLUMN active_memory_pressure INTEGER;",
        code: None,
    },
    Migration {
        version: 50,
        sql: "ALTER TABLE machine_snapshots ADD COLUMN fseventsd_rss_mib INTEGER;",
        code: None,
    },
    Migration {
        version: 51,
        sql: "",
        code: Some(routing_migrations::backfill_os_requirements),
    },
    Migration {
        version: 52,
        sql: "ALTER TABLE tips ADD COLUMN observed_failures TEXT;",
        code: None,
    },
    Migration {
        version: 53,
        sql: "ALTER TABLE regressions ADD COLUMN landing_attribution TEXT;",
        code: None,
    },
    Migration {
        version: 54,
        sql: include_str!("metrics_ingest.sql"),
        code: Some(metrics::number_existing_rows),
    },
    Migration {
        version: 55,
        sql: include_str!("external_edges.sql"),
        code: None,
    },
    Migration {
        version: 56,
        sql: "",
        code: Some(routing_migrations::soften_regression_pins),
    },
    Migration {
        version: 57,
        sql: include_str!("action_runs.sql"),
        code: None,
    },
    Migration {
        version: 58,
        sql: include_str!("workers_last_running.sql"),
        code: None,
    },
    Migration {
        version: 59,
        sql: include_str!("landing_recoveries.sql"),
        code: None,
    },
    Migration {
        version: 60,
        sql: include_str!("tip_round_sleep.sql"),
        code: None,
    },
    Migration {
        version: 61,
        sql: include_str!("check_retirements.sql"),
        code: None,
    },
    Migration {
        version: 62,
        sql: include_str!("landing_freeze_retries.sql"),
        code: None,
    },
    Migration {
        version: 63,
        sql: include_str!("cloud_tokens.sql"),
        code: Some(cloud_tokens::create_revoke_trigger),
    },
    Migration {
        version: 64,
        sql: include_str!("cloud_token_limits.sql"),
        code: Some(cloud_tokens::replace_revoke_trigger),
    },
    Migration {
        version: 65,
        sql: include_str!("cloud_manual_launches.sql"),
        code: None,
    },
    Migration {
        version: 66,
        sql: include_str!("listing_texts.sql"),
        code: None,
    },
    Migration {
        version: 67,
        sql: include_str!("ticket_signatures.sql"),
        code: None,
    },
    Migration {
        version: 68,
        sql: include_str!("machine_replacements.sql"),
        code: Some(machine_replacement::backfill),
    },
    Migration {
        version: 69,
        sql: include_str!("history_actors.sql"),
        code: None,
    },
    Migration {
        version: 70,
        sql: include_str!("candidates.sql"),
        code: None,
    },
    Migration {
        version: 71,
        sql: include_str!("flaky_unfiled.sql"),
        code: None,
    },
    Migration {
        version: 72,
        sql: include_str!("landing_freeze_retries_keys.sql"),
        code: None,
    },
    Migration {
        version: 73,
        sql: include_str!("fix_outcome_harness.sql"),
        code: None,
    },
    Migration {
        version: 74,
        sql: include_str!("flaky_interrupted.sql"),
        code: None,
    },
    Migration {
        version: 75,
        sql: include_str!("action_runs_reported.sql"),
        code: None,
    },
    Migration {
        version: 76,
        sql: "ALTER TABLE records ADD COLUMN bytes_freed INTEGER;",
        code: None,
    },
    Migration {
        version: 77,
        sql: "ALTER TABLE reservations ADD COLUMN waited_for_cap INTEGER NOT NULL DEFAULT 0;",
        code: None,
    },
    Migration {
        version: 78,
        sql: include_str!("cloud_token_progress.sql"),
        code: None,
    },
    Migration {
        version: 79,
        sql: "ALTER TABLE records ADD COLUMN disk TEXT;",
        code: None,
    },
    Migration {
        version: 80,
        sql: "ALTER TABLE tip_rounds ADD COLUMN decisions TEXT;",
        code: None,
    },
    Migration {
        version: 81,
        sql: include_str!("frozen_stats.sql"),
        code: None,
    },
    Migration {
        version: 82,
        sql: include_str!("emergency_history.sql"),
        code: None,
    },
    Migration {
        version: 83,
        sql: include_str!("check_run_days.sql"),
        code: None,
    },
    Migration {
        version: 84,
        sql: include_str!("tip_round_spans.sql"),
        code: None,
    },
    Migration {
        version: 85,
        // Null for units recorded before the wrapper looked for another hash of the crate.
        sql: "ALTER TABLE compile_units ADD COLUMN hash_changed INTEGER;",
        code: None,
    },
    Migration {
        version: 86,
        sql: "",
        code: Some(renumber::follow_aliases),
    },
    Migration {
        version: 87,
        sql: "ALTER TABLE machine_snapshots ADD COLUMN state_free_bytes INTEGER;",
        code: None,
    },
];

/// The size, in bytes, the hub's write-ahead log is cut back to after a checkpoint. Without a
/// limit the log stays at the largest size it ever reached, 1.3 GB on 2026-12-03.
pub const JOURNAL_SIZE_LIMIT: i64 = 256 * 1024 * 1024;

/// Opens (creating if needed) and migrates the hub's database. Its waits for the write lock
/// queue in this process (see [`write_queue`]).
pub fn open(path: &Path) -> Result<Connection> {
    let conn = migrate::open(path, MIGRATIONS)?;
    conn.pragma_update(None, "journal_size_limit", JOURNAL_SIZE_LIMIT)?;
    write_queue::install(&conn)?;
    Ok(conn)
}

/// Opens an existing hub database for reading only: no migration, no write-ahead log setting,
/// nothing created. A tool run against the live hub's file, such as `ignite gate replay` built
/// from a newer commit, must not migrate it under the running hub.
pub fn open_read_only(path: &Path) -> Result<Connection> {
    migrate::open_read_only(path)
}

/// A migrated in-memory hub database, for tests.
pub fn open_in_memory() -> Result<Connection> {
    migrate::open_in_memory(MIGRATIONS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_database_is_at_the_last_version() {
        let conn = open_in_memory().unwrap();
        assert_eq!(migrate::version(&conn).unwrap(), MIGRATIONS.len() as u32);
    }

    #[test]
    fn every_migration_is_additive_unless_it_says_otherwise() {
        migrate::assert_additive_unless_breaking(MIGRATIONS);
        // Only the rewrite of ticket IDs into capitals and the rebuild of the fix outcomes table
        // (a CHECK constraint cannot be widened in place) are breaking, so a rollback to a
        // release after them still opens.
        let breaking: Vec<u32> = MIGRATIONS
            .iter()
            .filter(|m| m.breaking())
            .map(|m| m.version)
            .collect();
        assert_eq!(breaking, [12, 73]);
    }

    /// `select` names the live columns. The retired owner column stays in the schema.
    #[test]
    fn the_ticket_column_list_matches_the_live_columns() {
        let conn = open_in_memory().unwrap();
        let actual: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('tickets') WHERE name != 'owner'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|name| name.unwrap())
            .collect();
        let listed: Vec<&str> = tickets::TICKET_COLUMNS.split(',').map(str::trim).collect();
        assert_eq!(actual, listed);
    }

    #[test]
    fn the_row_structs_match_the_schema() {
        let conn = open_in_memory().unwrap();
        crate::test_support::assert_rows_match_schema(&conn, rows::TABLES);
    }

    #[test]
    fn a_read_only_open_neither_migrates_nor_writes() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-hub-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.sqlite");
        let _ = std::fs::remove_file(&path);
        // A database one migration behind this build, as the live hub's is when a newer
        // binary reads it.
        let behind = MIGRATIONS.len() - 1;
        let mut old = rusqlite::Connection::open(&path).unwrap();
        migrate::apply(&mut old, &MIGRATIONS[..behind]).unwrap();
        drop(old);
        let conn = open_read_only(&path).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, behind.to_string());
        assert!(
            conn.execute("INSERT INTO aliases VALUES ('a', 'b.1')", [])
                .is_err()
        );
        drop(conn);
        assert!(open_read_only(&dir.join("missing.sqlite")).is_err());
        assert!(!dir.join("missing.sqlite").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reopening_a_file_keeps_its_rows() {
        let dir =
            ignite_core::test_files::temp_dir().join(format!("ignite-hub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.sqlite");
        let _ = std::fs::remove_file(&path);
        open(&path)
            .unwrap()
            .execute("INSERT INTO aliases VALUES ('old', 'a.1')", [])
            .unwrap();
        let conn = open(&path).unwrap();
        let id: String = conn
            .query_row("SELECT id FROM aliases WHERE alias = 'old'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(id, "a.1");
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
