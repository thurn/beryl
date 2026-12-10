//! Compare-and-set selection of the commit the fleet verifies together.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use ignite_core::ids::Commit;
use ignite_core::protocol::hub::ResultKey;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{TipCandidate, TipCandidateUpdate};

use super::{meta, results::parse, tips::seen};
use crate::Result;

pub(super) const CANDIDATE_KEY: &str = "tip_candidate";

/// Place an ancestor before its descendant in tip history. If the two had the same first-seen
/// time, recording the ancestor as verified would hide the descendant's failure from upkeep.
pub(super) fn see_candidate(
    conn: &Connection,
    commit: &Commit,
    failed_descendant: Option<&Commit>,
    now: Timestamp,
) -> Result<()> {
    if let Some(descendant) = failed_descendant {
        let descendant_seen: Option<String> = conn
            .query_row(
                "SELECT seen FROM tips WHERE commit_sha = ?1",
                [descendant.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        let seen = descendant_seen
            .map(|at| parse::<Timestamp>("tip's first-seen time", &at))
            .transpose()?
            .unwrap_or(now)
            .plus_seconds(-0.001);
        conn.execute(
            "INSERT INTO tips (commit_sha, seen, verified, state) VALUES (?1, ?2, NULL, 'seen')
             ON CONFLICT(commit_sha) DO UPDATE SET seen = min(tips.seen, excluded.seen)",
            params![commit.as_str(), seen.to_string()],
        )?;
    } else {
        seen(conn, commit.as_str(), now)?;
    }
    Ok(())
}

pub fn candidate(conn: &Connection) -> Result<Option<TipCandidate>> {
    meta::get(conn, CANDIDATE_KEY)
}

/// Lets the next tip round move past the current candidate once a regression or justiciar fix
/// lands at `landed_commit`, so rounds do not keep starting on a pre-fix commit that fails.
///
/// Only a candidate that has failed is handed on: a fallback to an earlier landing, or a tip
/// with a recorded verdict failure or an observed failure. A fix cannot help a candidate that
/// no machine has seen fail, and its rounds may still verify it and move `master`. On
/// 2026-12-09 from 06:47 to 12:11, ten fix landings each handed on a candidate that had not
/// failed. The next landing replaced it, and the tip loop stopped the macOS rounds on it 15
/// minutes later, though those rounds needed 35 to 57 minutes. Six tips in a row were
/// superseded without a verdict, and the Linux verifier waited five hours on macOS checks.
pub fn allow_newer_candidate(conn: &Connection, landed_commit: &str) -> Result<()> {
    let Some(mut selected) = candidate(conn)?
        .filter(|tip| tip.commit.as_str() != landed_commit && !tip.retry_on_new_tip)
    else {
        return Ok(());
    };
    if selected.failed_descendant().is_some() || has_failed(conn, &selected.commit)? {
        selected.retry_on_new_tip = true;
        meta::put(conn, CANDIDATE_KEY, &selected)?;
    }
    Ok(())
}

/// Whether `commit` has a recorded failed verdict or a failure a round observed at it.
fn has_failed(conn: &Connection, commit: &Commit) -> Result<bool> {
    let failed: Option<bool> = conn
        .query_row(
            "SELECT failure IS NOT NULL OR observed_failures IS NOT NULL
             FROM tips WHERE commit_sha = ?1",
            [commit.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(failed.unwrap_or(false))
}

/// Whether any of `checks` has no open regression ticket. A failure that has one does not let
/// newer staging replace the candidate (see `tips::note_check_failures`).
///
/// That check fails at every tip until its fix lands, and the fix's landing hands the candidate
/// on itself ([`allow_newer_candidate`]). Handing it on at each failure ended every round
/// instead: the tip loop stops a round 15 minutes after its candidate is replaced, and rounds
/// took 25 to 45 minutes. On 2026-12-02 from 21:10 to 22:37 an open regression's oracle check
/// failed at each tip, and five rounds in a row on two machines were stopped before their
/// verdicts. A pytest check that a 19:17 landing broke was not run until 22:41 and not filed
/// until 22:47, and `master` waited on it after the oracle fix landed.
pub(super) fn any_unticketed(conn: &Connection, checks: &[ResultKey]) -> Result<bool> {
    let mut statement = conn.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM regressions r JOIN tickets t ON t.id = r.ticket
         WHERE r.check_name = ?1 AND t.status != 'closed' AND r.state IN (?2, ?3))",
    )?;
    for key in checks {
        let ticketed: bool = statement.query_row(
            params![key.check.as_str(), super::tips::OPEN, super::tips::REOPENED],
            |row| row.get(0),
        )?;
        if !ticketed {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One machine's selection wins even when two machines fetch different staging tips.
pub fn update_candidate(
    conn: &mut Connection,
    update: &TipCandidateUpdate,
    now: Timestamp,
) -> Result<bool> {
    update_selection(conn, update, now, false)
}

/// Older daemons only send commit and retry fields. They can hand off to another staging
/// commit, but cannot change the retry flag or schedule another fallback on that snapshot.
pub fn update_legacy_candidate(
    conn: &mut Connection,
    update: &TipCandidateUpdate,
    now: Timestamp,
) -> Result<bool> {
    update_selection(conn, update, now, true)
}

fn update_selection(
    conn: &mut Connection,
    update: &TipCandidateUpdate,
    now: Timestamp,
    legacy: bool,
) -> Result<bool> {
    let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let selected = candidate(&transaction)?;
    let mut replacement = update.replacement.clone();
    if selected != update.expected {
        let Some(current) = selected.as_ref().filter(|current| {
            legacy
                && current.fallback.is_some()
                && replacement.fallback.is_none()
                && replacement.commit != current.commit
                && update.expected.as_ref().is_some_and(|expected| {
                    expected.fallback.is_none()
                        && expected.commit == current.commit
                        && expected.retry_on_new_tip == current.retry_on_new_tip
                })
        }) else {
            return Ok(false);
        };
        if current.failed_descendant() == Some(&replacement.commit) {
            // The older daemon returned to the original failed tip. Keep the search settled.
            replacement = TipCandidate::exhausted(replacement.commit);
        }
    }
    see_candidate(
        &transaction,
        &replacement.commit,
        replacement.failed_descendant(),
        now,
    )?;
    meta::put(&transaction, CANDIDATE_KEY, &replacement)?;
    transaction.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ignite_core::ids::{CheckName, InputHash, TicketId};
    use ignite_core::protocol::hub::{FoundBy, RegressionReport, TipCheckFailures};

    use crate::hub::tips::{note_check_failures, regression};

    fn key(check: &str) -> ResultKey {
        ResultKey {
            check: CheckName::new(check).unwrap(),
            hash: InputHash::new("1".repeat(64)).unwrap(),
            platform: None,
        }
    }

    /// Files an open regression of `check` on ticket `ticket`, which is not closed.
    fn ticketed(conn: &Connection, check: &str, ticket: &str) {
        conn.execute(
            "INSERT INTO tickets (id, title, status, created_at, created_by, updated_at, version)
             VALUES (?1, ?1, 'open', '2026-12-02T20:55:00Z', 't', '2026-12-02T20:55:00Z', 0)",
            params![ticket],
        )
        .unwrap();
        let report = RegressionReport {
            check: CheckName::new(check).unwrap(),
            first_bad: Commit::new("1111").unwrap(),
            last_good: Commit::new("0000").unwrap(),
            caused_by: Some(TicketId::new("t.1").unwrap()),
            output: "boom".to_owned(),
            suspects: Vec::new(),
            platform: None,
            search: None,
            found_by: FoundBy::TipVerification,
            detected_at: None,
        };
        regression(conn, &report, ticket).unwrap();
    }

    /// The candidate after a round reports `checks` failing at it.
    fn after_failures(checks: &[&str]) -> TipCandidate {
        let mut conn = crate::hub::open_in_memory().unwrap();
        ticketed(&conn, "oracle:known", "t.9");
        let tip = Commit::new("bbbb").unwrap();
        let select = TipCandidateUpdate {
            superseding: false,
            expected: None,
            replacement: TipCandidate::staging(tip.clone()),
        };
        assert!(update_candidate(&mut conn, &select, Timestamp::EPOCH).unwrap());
        let report = TipCheckFailures {
            commit: tip,
            checks: checks.iter().map(|check| key(check)).collect(),
        };
        note_check_failures(&mut conn, &report).unwrap();
        candidate(&conn).unwrap().unwrap()
    }

    #[test]
    fn a_failure_with_an_open_regression_keeps_the_candidate() {
        assert!(!after_failures(&["oracle:known"]).retry_on_new_tip);
    }

    #[test]
    fn a_failure_with_no_regression_lets_newer_staging_replace_the_candidate() {
        assert!(after_failures(&["oracle:known", "pytest:new"]).retry_on_new_tip);
    }

    /// The candidate after a fix lands at a later commit, with `checks` seen failing first.
    fn after_fix(checks: &[&str]) -> TipCandidate {
        let mut conn = crate::hub::open_in_memory().unwrap();
        let tip = Commit::new("bbbb").unwrap();
        let select = TipCandidateUpdate {
            superseding: false,
            expected: None,
            replacement: TipCandidate::staging(tip.clone()),
        };
        assert!(update_candidate(&mut conn, &select, Timestamp::EPOCH).unwrap());
        ticketed(&conn, "oracle:known", "t.9");
        let report = TipCheckFailures {
            commit: tip,
            checks: checks.iter().map(|check| key(check)).collect(),
        };
        note_check_failures(&mut conn, &report).unwrap();
        allow_newer_candidate(&conn, "cccc").unwrap();
        candidate(&conn).unwrap().unwrap()
    }

    #[test]
    fn a_fix_landing_keeps_a_candidate_that_has_not_failed() {
        assert!(!after_fix(&[]).retry_on_new_tip);
    }

    #[test]
    fn a_fix_landing_hands_on_a_candidate_that_failed() {
        assert!(after_fix(&["oracle:known"]).retry_on_new_tip);
    }

    #[test]
    fn an_older_daemon_can_handoff_but_cannot_reopen_a_settled_fallback() {
        let mut conn = crate::hub::open_in_memory().unwrap();
        let now = Timestamp::EPOCH;
        let failed = Commit::new("dddd").unwrap();
        let earlier = TipCandidate::ancestor(Commit::new("bbbb").unwrap(), failed.clone());
        let install = TipCandidateUpdate {
            superseding: false,
            expected: None,
            replacement: earlier.clone(),
        };
        assert!(update_candidate(&mut conn, &install, now).unwrap());
        let handoff = TipCandidateUpdate {
            superseding: false,
            expected: Some(TipCandidate::staging(earlier.commit)),
            replacement: TipCandidate::staging(failed.clone()),
        };
        assert!(!update_candidate(&mut conn, &handoff, now).unwrap());
        assert!(update_legacy_candidate(&mut conn, &handoff, now).unwrap());

        let exhausted = TipCandidate::exhausted(failed);
        assert_eq!(candidate(&conn).unwrap(), Some(exhausted.clone()));
        let mut old_snapshot = exhausted.clone();
        old_snapshot.fallback = None;
        let fix = TipCandidate::staging(Commit::new("eeee").unwrap());
        let advance = TipCandidateUpdate {
            superseding: false,
            expected: Some(old_snapshot),
            replacement: fix.clone(),
        };
        assert!(update_legacy_candidate(&mut conn, &advance, now).unwrap());
        let stale = TipCandidateUpdate {
            superseding: false,
            expected: Some(exhausted),
            replacement: install.replacement,
        };
        assert!(!update_candidate(&mut conn, &stale, now).unwrap());
        assert_eq!(candidate(&conn).unwrap(), Some(fix));
    }
}
