//! Audited retirements of deleted regression checks, and verified-tip absence queries.

use rusqlite::{Connection, OptionalExtension, params};

use ignite_core::ids::Commit;
use ignite_core::time::Timestamp;

use crate::hub::results::parse;
use crate::{Result, StoreError};

/// One audited check retirement.
#[derive(Clone, Copy, Debug)]
pub struct Retirement<'a> {
    pub check: &'a str,
    pub ticket: &'a str,
    pub commit: &'a str,
    pub actor: &'a str,
    pub machine: &'a str,
    pub note: &'a str,
    /// Where the authoritative listing confirmed the deletion (`candidate-listing` or
    /// `verified-tip`).
    pub evidence: &'a str,
    pub at: Timestamp,
}

/// Records an audited retirement in `check_retirements`.
pub fn record(conn: &Connection, retirement: &Retirement<'_>) -> Result<()> {
    conn.execute(
        "INSERT INTO check_retirements
           (check_name, ticket, commit_sha, actor, machine, note, evidence, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            retirement.check,
            retirement.ticket,
            retirement.commit,
            retirement.actor,
            retirement.machine,
            retirement.note,
            retirement.evidence,
            retirement.at.to_string(),
        ],
    )?;
    Ok(())
}

/// The commit recorded on the most recent retirement of `check`, if any.
pub fn last_commit(conn: &Connection, check: &str) -> Result<Option<Commit>> {
    let commit: Option<String> = conn
        .query_row(
            "SELECT commit_sha FROM check_retirements
             WHERE check_name = ?1 ORDER BY id DESC LIMIT 1",
            params![check],
            |row| row.get(0),
        )
        .optional()?;
    commit.map(|sha| parse("commit", &sha)).transpose()
}

/// Whether the latest verified tip confirms `check` is absent from a successful authoritative
/// listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifiedAbsence {
    /// Confirmed absent at this latest verified tip.
    Confirmed(Commit),
    /// No tip has been verified yet.
    NoVerifiedTip,
    /// The latest verified tip predates the regression's failing commit.
    PredatesFailure { verified: Commit, first_bad: String },
    /// The latest verified tip did not confirm `check` absent (still listed, or its family's
    /// listing failed, was incomplete, or was skipped/deferred).
    NotConfirmed(Commit),
}

/// Checks whether the latest verified tip positively confirmed `check` absent from a successful
/// authoritative listing, and is not older than `first_bad` when `first_bad` is a known tip.
pub fn latest_verified_absence(
    conn: &Connection,
    check: &str,
    first_bad: &str,
) -> Result<VerifiedAbsence> {
    let tip: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT commit_sha, seen, regression_absences FROM tips
             WHERE state = 'verified' ORDER BY seen DESC, commit_sha DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((commit_sha, seen, absences)) = tip else {
        return Ok(VerifiedAbsence::NoVerifiedTip);
    };
    let commit: Commit = parse("tip", &commit_sha)?;
    let bad_seen: Option<String> = conn
        .query_row(
            "SELECT seen FROM tips WHERE commit_sha = ?1",
            params![first_bad],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(bad_seen) = bad_seen
        && commit_sha != first_bad
        && seen < bad_seen
    {
        return Ok(VerifiedAbsence::PredatesFailure {
            verified: commit,
            first_bad: first_bad.to_owned(),
        });
    }
    let Some(raw) = absences else {
        return Ok(VerifiedAbsence::NotConfirmed(commit));
    };
    let absent: Vec<String> = serde_json::from_str(&raw)
        .map_err(|error| StoreError::Invalid(format!("stored regression absences: {error}")))?;
    if absent.iter().any(|name| name == check) {
        Ok(VerifiedAbsence::Confirmed(commit))
    } else {
        Ok(VerifiedAbsence::NotConfirmed(commit))
    }
}
