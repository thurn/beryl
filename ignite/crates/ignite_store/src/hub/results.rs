//! The result cache: outcomes by check, input hash and platform.
//!
//! A portable check (`platforms = "any"`) has `platform: None` in its key and is stored with an
//! empty platform, so every machine finds it. A platform-specific check is stored under its own
//! operating system and found only by a lookup that names that system.
//!
//! Only `pass` and `fail` are stored. An `incomplete` run says nothing about the check, and a
//! `flaky` one is kept in the `flaky` table (see [`crate::hub::checks::record_flaky`]), not as a
//! cached outcome.

use std::fmt::Display;
use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{CachedResult, NewResult, ResultKey};
use ignite_core::time::Timestamp;

use crate::hub::check_run_days;
use crate::{Result, StoreError};

/// Entries nobody has looked up for this many days are deleted. A lookup marks an entry at most
/// once a day ([`TOUCH_SECONDS`]), so three days keep every entry still in use with two days to
/// spare. At 30 days the table and its indexes were 6.7 GB of the hub's 15 GB database on
/// 2026-12-03, and at 7 days still 5.7 GiB (11 million entries) on 2026-12-11: about 520 bytes
/// an entry with its share of the `results_lookup` index, which repeats the whole key. Most
/// entries are for input hashes that no tree has asked about since the day they were stored, so
/// the shorter retention costs few cache hits.
pub const KEEP_DAYS: f64 = 3.0;

/// The retention that upkeep falls back to while the hub's volume is short of space
/// (`ignite_hub::upkeep::reclaim`): still more than the day between two marks of an entry in use.
pub const SHORT_KEEP_DAYS: f64 = 2.0;

/// Turns a value that fails validation (a malformed ID in a stored row) into a store error.
pub(super) fn parse<T: FromStr>(what: &str, text: &str) -> Result<T>
where
    T::Err: Display,
{
    text.parse()
        .map_err(|error| StoreError::Invalid(format!("stored {what} {text:?}: {error}")))
}

fn platform_text(key: &ResultKey) -> &'static str {
    key.platform.map_or("", |os| os.as_str())
}

fn outcome_text(outcome: Outcome) -> Option<&'static str> {
    match outcome {
        Outcome::Pass => Some("pass"),
        Outcome::Fail => Some("fail"),
        Outcome::Flaky | Outcome::Incomplete => None,
    }
}

/// How long after an entry was last marked as looked up a lookup marks it again. [`prune`]
/// deletes entries nobody looked up for [`KEEP_DAYS`] days, so a mark that is up to a day old
/// changes when an entry is deleted by at most a day.
///
/// Marking every hit made each lookup a write: one `UPDATE` per hit, each moving the entry in
/// the `results_lookup` index, all inside a transaction that held the hub's write lock. A lookup
/// carries every check of a tip, tens of thousands of keys, so heartbeats, result stores and
/// the other writers behind it failed with `database is locked`.
pub const TOUCH_SECONDS: f64 = 86_400.0;

/// How many entries one transaction of [`prune`] deletes, and how many such transactions one
/// call runs. A writer waiting on the hub waits for one batch at most, and one call per upkeep
/// pass deletes far more entries than the cache gains in a minute: 100,000 a pass, so cutting
/// the retention from 30 days to 7 deleted the 12 million entries it expired in about two hours.
const PRUNE_BATCH: i64 = 2_000;
const PRUNE_BATCHES: usize = 50;

/// One entry per key, in order. Each hit not marked as looked up in the last
/// [`TOUCH_SECONDS`] is marked at `now`.
///
/// The reads take no write lock. The marks, when any are due, are written afterwards in one
/// short transaction of their own, so `conn` must not be inside a transaction already.
pub fn lookup(
    conn: &Connection,
    keys: &[ResultKey],
    now: Timestamp,
) -> Result<Vec<Option<CachedResult>>> {
    let touch_before = now.plus_seconds(-TOUCH_SECONDS).to_string();
    let mut select = conn.prepare_cached(
        "SELECT outcome, machine, record, at, output, last_lookup FROM results
         WHERE check_name = ?1 AND hash = ?2 AND platform = ?3",
    )?;
    let mut found = Vec::with_capacity(keys.len());
    let mut due: Vec<&ResultKey> = Vec::new();
    for key in keys {
        let row = select
            .query_row(
                params![key.check.as_str(), key.hash.as_str(), platform_text(key)],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((outcome, machine, record, at, output, last_lookup)) = row else {
            found.push(None);
            continue;
        };
        if last_lookup < touch_before {
            due.push(key);
        }
        let outcome = match outcome.as_str() {
            "pass" => Outcome::Pass,
            "fail" => Outcome::Fail,
            other => return Err(StoreError::Invalid(format!("stored outcome {other:?}"))),
        };
        found.push(Some(CachedResult {
            key: key.clone(),
            outcome,
            machine: parse("machine", &machine)?,
            record: ignite_core::ids::RecordId(u64::try_from(record).unwrap_or_default()),
            at: parse("time", &at)?,
            output,
        }));
    }
    drop(select);
    if !due.is_empty() {
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        {
            let mut touch = tx.prepare_cached(
                "UPDATE results SET last_lookup = ?4
                 WHERE check_name = ?1 AND hash = ?2 AND platform = ?3 AND last_lookup < ?4",
            )?;
            let now = now.to_string();
            for key in due {
                touch.execute(params![
                    key.check.as_str(),
                    key.hash.as_str(),
                    platform_text(key),
                    now
                ])?;
            }
        }
        tx.commit()?;
    }
    Ok(found)
}

/// Whether each key has a stored result, in order. Unlike [`lookup`] it marks nothing as looked
/// up: asking whether a check still needs a run does not use its result.
pub fn stored(conn: &Connection, keys: &[ResultKey]) -> Result<Vec<bool>> {
    let mut select = conn.prepare_cached(
        "SELECT 1 FROM results WHERE check_name = ?1 AND hash = ?2 AND platform = ?3",
    )?;
    keys.iter()
        .map(|key| {
            let args = params![key.check.as_str(), key.hash.as_str(), platform_text(key)];
            Ok(select.exists(args)?)
        })
        .collect()
}

/// Stores each result that is a pass or a failure, replacing an entry with the same key, and
/// counts it as a run on today's row of its check and stage in `check_run_days` (see
/// [`super::check_run_days`]). A result that repeats the outcome, machine and record of the
/// entry it replaces is a batch sent twice and is not counted again. The record tells a resent
/// batch from a check run again on the same inputs (`--rerun`, which runs a cached failure
/// again), whose run has a record of its own. A result with record 0 (its record was queued)
/// is always counted.
pub fn store(conn: &mut Connection, results: &[NewResult], now: Timestamp) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    {
        let mut previous = tx.prepare_cached(
            "SELECT outcome, machine, record FROM results
             WHERE check_name = ?1 AND hash = ?2 AND platform = ?3",
        )?;
        let mut insert = tx.prepare_cached(
            "INSERT OR REPLACE INTO results
               (check_name, hash, platform, outcome, machine, record, at, last_lookup, output)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8)",
        )?;
        for result in results {
            let Some(outcome) = outcome_text(result.outcome) else {
                continue;
            };
            let key = params![
                result.key.check.as_str(),
                result.key.hash.as_str(),
                platform_text(&result.key)
            ];
            let record = i64::try_from(result.record.0).unwrap_or(i64::MAX);
            let repeat = record != 0
                && previous
                    .query_row(key, |row| {
                        Ok(row.get::<_, String>(0)? == outcome
                            && row.get::<_, String>(1)? == result.machine.as_str()
                            && row.get::<_, i64>(2)? == record)
                    })
                    .optional()?
                    .unwrap_or(false);
            insert.execute(params![
                result.key.check.as_str(),
                result.key.hash.as_str(),
                platform_text(&result.key),
                outcome,
                result.machine.as_str(),
                record,
                now.to_string(),
                result.output,
            ])?;
            if !repeat {
                // CPU time is measured on every machine, whereas instructions are counted only
                // on some, so the day's CPU seconds come from `cpu_ms` whatever unit the
                // check's cost history keeps.
                let cpu_s = result.cost.cpu_ms as f64 / 1000.0;
                check_run_days::count(
                    &tx,
                    result.key.check.as_str(),
                    result.stage,
                    result.outcome == Outcome::Fail,
                    cpu_s,
                    now,
                )?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// Deletes entries nobody has looked up for [`KEEP_DAYS`] days, up to [`PRUNE_BATCHES`]
/// batches of [`PRUNE_BATCH`] entries, each batch in its own transaction, and the verdicts
/// that passed more than 30 days ago ([`super::verdicts::prune`]); returns how many entries it
/// deleted. Upkeep calls it on every pass.
pub fn prune(conn: &Connection, now: Timestamp) -> Result<u64> {
    prune_older_than(conn, now, KEEP_DAYS)
}

/// [`prune`] with entries kept for `keep_days` days instead of [`KEEP_DAYS`].
pub fn prune_older_than(conn: &Connection, now: Timestamp, keep_days: f64) -> Result<u64> {
    let cutoff = now.plus_seconds(-keep_days * 86_400.0).to_string();
    let mut deleted = 0;
    for _ in 0..PRUNE_BATCHES {
        let batch = conn.execute(
            "DELETE FROM results WHERE (check_name, hash, platform) IN (
               SELECT check_name, hash, platform FROM results WHERE last_lookup < ?1 LIMIT ?2)",
            params![cutoff, PRUNE_BATCH],
        )?;
        deleted += batch as u64;
        if (batch as i64) < PRUNE_BATCH {
            break;
        }
    }
    super::verdicts::prune(conn, now)?;
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub;
    use ignite_core::config::Os;
    use ignite_core::ids::{CheckName, InputHash, MachineId, RecordId};

    const DAY: f64 = 86_400.0;

    fn start() -> Timestamp {
        "2026-11-01T00:00:00.000Z".parse().unwrap()
    }

    fn key(check: &str, digit: char, platform: Option<Os>) -> ResultKey {
        ResultKey {
            check: CheckName::new(check).unwrap(),
            hash: InputHash::new(digit.to_string().repeat(64)).unwrap(),
            platform,
        }
    }

    fn new_result(key: &ResultKey, outcome: Outcome) -> NewResult {
        NewResult {
            key: key.clone(),
            outcome,
            machine: MachineId::new("m-1").unwrap(),
            record: RecordId(7),
            output: (outcome == Outcome::Fail).then(|| "out/1.log".to_owned()),
            cost: ignite_core::protocol::hub::ResultCost::default(),
            areas: Vec::new(),
            stage: None,
        }
    }

    #[test]
    fn a_portable_result_is_found_whichever_machine_asks_and_a_platform_one_only_by_its_own() {
        let mut conn = hub::open_in_memory().unwrap();
        let portable = key("rust:a", '1', None);
        let macos = key("ui:b", '2', Some(Os::Macos));
        store(
            &mut conn,
            &[
                new_result(&portable, Outcome::Pass),
                new_result(&macos, Outcome::Fail),
            ],
            start(),
        )
        .unwrap();

        // The same check and hash looked up as the other kind misses.
        let portable_as_macos = key("rust:a", '1', Some(Os::Macos));
        let macos_as_portable = key("ui:b", '2', None);
        let found = lookup(
            &conn,
            &[
                portable.clone(),
                macos.clone(),
                portable_as_macos,
                macos_as_portable,
                key("rust:a", '3', None),
            ],
            start(),
        )
        .unwrap();
        assert_eq!(found[0].as_ref().unwrap().outcome, Outcome::Pass);
        let failure = found[1].as_ref().unwrap();
        assert_eq!(failure.outcome, Outcome::Fail);
        assert_eq!(failure.output.as_deref(), Some("out/1.log"));
        assert_eq!(failure.record, RecordId(7));
        assert_eq!(failure.at, start());
        assert!(found[2].is_none() && found[3].is_none() && found[4].is_none());
    }

    #[test]
    fn incomplete_and_flaky_outcomes_are_never_stored() {
        let mut conn = hub::open_in_memory().unwrap();
        let incomplete = key("rust:a", '1', None);
        let flaky = key("rust:b", '1', None);
        store(
            &mut conn,
            &[
                new_result(&incomplete, Outcome::Incomplete),
                new_result(&flaky, Outcome::Flaky),
            ],
            start(),
        )
        .unwrap();
        let count: i64 = conn
            .query_row("SELECT count(*) FROM results", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn storing_again_replaces_the_entry() {
        let mut conn = hub::open_in_memory().unwrap();
        let k = key("rust:a", '1', None);
        store(&mut conn, &[new_result(&k, Outcome::Fail)], start()).unwrap();
        store(&mut conn, &[new_result(&k, Outcome::Pass)], start()).unwrap();
        let found = lookup(&conn, &[k], start()).unwrap();
        assert_eq!(found[0].as_ref().unwrap().outcome, Outcome::Pass);
    }

    #[test]
    fn pruning_keeps_an_entry_looked_up_yesterday_and_deletes_an_untouched_one() {
        let mut conn = hub::open_in_memory().unwrap();
        let used = key("rust:used", '1', None);
        let idle = key("rust:idle", '1', None);
        store(
            &mut conn,
            &[
                new_result(&used, Outcome::Pass),
                new_result(&idle, Outcome::Pass),
            ],
            start(),
        )
        .unwrap();
        // 2 days on, someone looks `used` up; 4 days after storing, prune.
        let looked_up = start().plus_seconds(2.0 * DAY);
        lookup(&conn, std::slice::from_ref(&used), looked_up).unwrap();
        let now = start().plus_seconds(4.0 * DAY);
        assert_eq!(prune(&conn, now).unwrap(), 1);
        let found = lookup(&conn, &[used, idle], now).unwrap();
        assert!(found[0].is_some());
        assert!(found[1].is_none());
    }

    #[test]
    fn pruning_keeps_every_entry_within_three_days() {
        let mut conn = hub::open_in_memory().unwrap();
        let k = key("rust:a", '1', None);
        store(&mut conn, &[new_result(&k, Outcome::Pass)], start()).unwrap();
        assert_eq!(prune(&conn, start().plus_seconds(2.5 * DAY)).unwrap(), 0);
        // The shorter retention used while the volume is short of space deletes it.
        let pressed = start().plus_seconds(2.5 * DAY);
        assert_eq!(
            prune_older_than(&conn, pressed, SHORT_KEEP_DAYS).unwrap(),
            1
        );
    }

    fn last_lookup(conn: &Connection, k: &ResultKey) -> String {
        conn.query_row(
            "SELECT last_lookup FROM results WHERE check_name = ?1 AND hash = ?2",
            params![k.check.as_str(), k.hash.as_str()],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn a_lookup_marks_an_entry_again_only_a_day_after_its_last_mark() {
        let mut conn = hub::open_in_memory().unwrap();
        let k = key("rust:a", '1', None);
        store(&mut conn, &[new_result(&k, Outcome::Pass)], start()).unwrap();
        let soon = start().plus_seconds(DAY - 1.0);
        assert!(lookup(&conn, std::slice::from_ref(&k), soon).unwrap()[0].is_some());
        assert_eq!(last_lookup(&conn, &k), start().to_string());
        let later = start().plus_seconds(DAY + 1.0);
        lookup(&conn, std::slice::from_ref(&k), later).unwrap();
        assert_eq!(last_lookup(&conn, &k), later.to_string());
    }

    /// A lookup of entries marked within the day is answered while another connection holds the
    /// write lock, so it never waits behind a writer nor makes one wait.
    #[test]
    fn a_lookup_with_no_mark_due_is_answered_while_another_connection_writes() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-results-lookup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hub.db");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        let mut writer = hub::open(&path).unwrap();
        let k = key("rust:a", '1', None);
        store(&mut writer, &[new_result(&k, Outcome::Pass)], start()).unwrap();
        let reader = hub::open(&path).unwrap();
        reader.busy_timeout(std::time::Duration::ZERO).unwrap();
        let held = writer
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let found = lookup(
            &reader,
            std::slice::from_ref(&k),
            start().plus_seconds(60.0),
        );
        assert!(found.unwrap()[0].is_some());
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pruning_deletes_more_than_one_batch_in_a_call() {
        let mut conn = hub::open_in_memory().unwrap();
        let results: Vec<NewResult> = (0..=PRUNE_BATCH)
            .map(|n| {
                let mut k = key("rust:a", '1', None);
                k.hash = InputHash::new(format!("{n:064x}")).unwrap();
                new_result(&k, Outcome::Pass)
            })
            .collect();
        store(&mut conn, &results, start()).unwrap();
        let deleted = prune(&conn, start().plus_seconds(8.0 * DAY)).unwrap();
        assert_eq!(deleted, u64::try_from(PRUNE_BATCH + 1).unwrap());
    }
}
