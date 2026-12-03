//! Release candidate verdicts: what `ignite candidate <commit>` found at a commit on one
//! platform, and the size report of a release build there.
//!
//! The hub keeps one row per commit and platform. A newer run at the same commit and platform
//! replaces the verdict, and keeps the size report, which describes the commit's build rather
//! than the run. Upkeep deletes rows [`KEEP_DAYS`] days after their run finished.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use ignite_core::config::Os;
use ignite_core::protocol::hub::{
    CandidateOutcome, CandidateRecord, CandidateSize, CandidateSizeReport, CandidateVerdict,
};
use ignite_core::time::Timestamp;

use crate::hub::rows::Candidate;
use crate::{Result, StoreError};

/// How long a verdict is kept after its run finished.
pub const KEEP_DAYS: f64 = 90.0;

/// Stores `verdict` as its commit and platform's verdict. A verdict whose run finished before
/// the stored one's changes nothing, so a late report from an older run does not replace a
/// newer one. Returns whether the verdict was stored.
pub fn record(conn: &Connection, verdict: &CandidateVerdict) -> Result<bool> {
    let changed = conn.execute(
        "INSERT INTO candidates (commit_sha, platform, outcome, failing, skipped, missing,
                                 machine, started, finished)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (commit_sha, platform) DO UPDATE SET
             outcome = excluded.outcome, failing = excluded.failing,
             skipped = excluded.skipped, missing = excluded.missing,
             machine = excluded.machine, started = excluded.started,
             finished = excluded.finished
         WHERE excluded.finished >= candidates.finished",
        params![
            verdict.commit.as_str(),
            verdict.platform.as_str(),
            to_json(&verdict.outcome)?.trim_matches('"'),
            to_json(&verdict.failing)?,
            to_json(&verdict.skipped_flaky)?,
            to_json(&verdict.missing)?,
            verdict.machine.as_str(),
            verdict.started.map(|at| at.to_string()),
            verdict.at.to_string(),
        ],
    )?;
    Ok(changed > 0)
}

/// Stores `size` beside its commit and platform's verdict, replacing an earlier report.
/// Returns false, changing nothing, when no verdict is stored for them.
pub fn record_size(conn: &Connection, size: &CandidateSize) -> Result<bool> {
    let changed = conn.execute(
        "UPDATE candidates SET size_report = ?3 WHERE commit_sha = ?1 AND platform = ?2",
        params![
            size.commit.as_str(),
            size.platform.as_str(),
            to_json(&size.report)?
        ],
    )?;
    Ok(changed > 0)
}

/// What the hub holds for `commit`, one record per platform, sorted by platform.
pub fn for_commit(conn: &Connection, commit: &str) -> Result<Vec<CandidateRecord>> {
    let mut select = conn.prepare(
        "SELECT commit_sha, platform, outcome, failing, skipped, missing, machine, started,
                finished, size_report
         FROM candidates WHERE commit_sha = ?1 ORDER BY platform",
    )?;
    let rows = select
        .query_map(params![commit], |row| {
            Ok(Candidate {
                commit_sha: row.get(0)?,
                platform: row.get(1)?,
                outcome: row.get(2)?,
                failing: row.get(3)?,
                skipped: row.get(4)?,
                missing: row.get(5)?,
                machine: row.get(6)?,
                started: row.get(7)?,
                finished: row.get(8)?,
                size_report: row.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(record_of).collect()
}

/// The commit of the newest verdict on any platform, if any is stored.
pub fn newest_commit(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT commit_sha FROM candidates ORDER BY finished DESC, commit_sha LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

/// Deletes the verdicts whose run finished more than [`KEEP_DAYS`] days before `now`.
pub fn delete_expired(conn: &Connection, now: Timestamp) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM candidates WHERE finished < ?1",
        [now.plus_seconds(-KEEP_DAYS * 86_400.0).to_string()],
    )?)
}

fn record_of(row: Candidate) -> Result<CandidateRecord> {
    let platform: Os = from_json(&format!("\"{}\"", row.platform), "platform")?;
    let outcome: CandidateOutcome = from_json(&format!("\"{}\"", row.outcome), "outcome")?;
    let verdict = CandidateVerdict {
        commit: row.commit_sha.parse().map_err(|e| invalid("commit", &e))?,
        platform,
        outcome,
        failing: from_json(&row.failing, "failing checks")?,
        skipped_flaky: from_json(&row.skipped, "skipped checks")?,
        missing: from_json(&row.missing, "missing names")?,
        machine: row.machine.parse().map_err(|e| invalid("machine", &e))?,
        started: row
            .started
            .map(|at| at.parse::<Timestamp>())
            .transpose()
            .map_err(|e| invalid("start", &e))?,
        at: row.finished.parse().map_err(|e| invalid("finish", &e))?,
    };
    let size = row
        .size_report
        .map(|json| from_json::<CandidateSizeReport>(&json, "size report"))
        .transpose()?;
    Ok(CandidateRecord { verdict, size })
}

fn to_json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|e| invalid("value", &e))
}

fn from_json<T: DeserializeOwned>(json: &str, what: &str) -> Result<T> {
    serde_json::from_str(json).map_err(|e| invalid(what, &e))
}

fn invalid(what: &str, error: &impl std::fmt::Display) -> StoreError {
    StoreError::Invalid(format!("a candidate's {what}: {error}"))
}

#[cfg(test)]
mod tests {
    use ignite_core::protocol::hub::CandidateSizeFile;

    use super::*;
    use crate::hub;

    fn verdict(platform: Os, outcome: CandidateOutcome, at: &str) -> CandidateVerdict {
        CandidateVerdict {
            commit: "abcd1234".parse().unwrap(),
            platform,
            outcome,
            failing: if outcome == CandidateOutcome::Fail {
                vec!["unit:a".parse().unwrap()]
            } else {
                Vec::new()
            },
            skipped_flaky: vec!["unit:flaky".parse().unwrap()],
            missing: Vec::new(),
            machine: "m-1".parse().unwrap(),
            started: Some("2026-12-01T08:00:00Z".parse().unwrap()),
            at: at.parse().unwrap(),
        }
    }

    fn size(platform: Os) -> CandidateSize {
        CandidateSize {
            commit: "abcd1234".parse().unwrap(),
            platform,
            report: CandidateSizeReport {
                files: vec![CandidateSizeFile {
                    path: "game.dylib".to_owned(),
                    raw: 100,
                    compressed: 40,
                    group: Some("base".to_owned()),
                }],
            },
        }
    }

    #[test]
    fn a_newer_run_replaces_the_verdict_and_keeps_the_size_report() {
        let conn = hub::open_in_memory().unwrap();
        let failed = verdict(Os::Macos, CandidateOutcome::Fail, "2026-12-01T09:00:00Z");
        assert!(record(&conn, &failed).unwrap());
        assert!(record_size(&conn, &size(Os::Macos)).unwrap());
        let passed = verdict(Os::Macos, CandidateOutcome::Pass, "2026-12-01T10:00:00Z");
        assert!(record(&conn, &passed).unwrap());
        // A late report from the older run changes nothing.
        assert!(!record(&conn, &failed).unwrap());

        let windows = verdict(Os::Windows, CandidateOutcome::Fail, "2026-12-01T11:00:00Z");
        record(&conn, &windows).unwrap();
        let records = for_commit(&conn, "abcd1234").unwrap();
        assert_eq!(
            records,
            vec![
                CandidateRecord {
                    verdict: passed,
                    size: Some(size(Os::Macos).report),
                },
                CandidateRecord {
                    verdict: windows,
                    size: None,
                },
            ]
        );
        assert_eq!(newest_commit(&conn).unwrap().as_deref(), Some("abcd1234"));
        assert!(for_commit(&conn, "ffff").unwrap().is_empty());
    }

    #[test]
    fn a_size_report_needs_a_verdict_and_rows_expire_after_ninety_days() {
        let conn = hub::open_in_memory().unwrap();
        assert!(!record_size(&conn, &size(Os::Windows)).unwrap());
        record(
            &conn,
            &verdict(Os::Windows, CandidateOutcome::Pass, "2026-12-01T09:00:00Z"),
        )
        .unwrap();
        let finished: Timestamp = "2026-12-01T09:00:00Z".parse().unwrap();
        let day = 86_400.0;
        assert_eq!(
            delete_expired(&conn, finished.plus_seconds(89.0 * day)).unwrap(),
            0
        );
        assert_eq!(
            delete_expired(&conn, finished.plus_seconds(91.0 * day)).unwrap(),
            1
        );
        assert_eq!(newest_commit(&conn).unwrap(), None);
    }
}
