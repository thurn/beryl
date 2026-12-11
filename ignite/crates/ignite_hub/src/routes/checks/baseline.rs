//! A cloud landing's report can request a fleet run. Only a fleet result bound to the exact
//! staging commit and result key can allow a retry to leave the check out of the gate.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use ignite_core::config::Os;
use ignite_core::ids::TicketId;
use ignite_core::protocol::hub::{
    BaselineFailure, BaselineResolution, FoundBy, LandingRegression, RegressionReport,
};
use ignite_core::protocol::tickets::{Status, TicketFields};
use ignite_core::time::Timestamp;
use ignite_core::tipround::CulpritSearch;
use ignite_store::hub::{tickets, tips};
use ignite_store::{Result, StoreError};

use crate::routes::cloud::{BundleTarget, redact_text};
use crate::upkeep::filing::{self, Author, Filing, SIGNATURE_KEY, UPKEEP};
use crate::upkeep::{regressions, signature::Signature};

pub(in crate::routes) fn resolve(
    conn: &mut Connection,
    target: &BundleTarget,
    report: &BaselineFailure,
    now: Timestamp,
) -> Result<BaselineResolution> {
    let tip = ignite_git::refs::remote_tip(&target.repo, &target.remote, &target.staging)
        .map_err(|error| StoreError::Invalid(error.to_string()))?;
    if tip != report.baseline {
        return Ok(BaselineResolution::Moved { tip });
    }

    let check = report.key.check.as_str();
    if check.len() > 512 || redact_text(check) != check {
        return Err(StoreError::Rejected(
            "invalid check name for verification".to_owned(),
        ));
    }
    let platform = report.key.platform.map_or("", Os::as_str);
    let signature = Signature {
        subject: check.to_owned(),
        category: "baseline-verification".to_owned(),
        platform: platform.to_owned(),
        diagnostic: format!("{} {}", report.baseline, report.key.hash),
    };
    let cached = cached_evidence(conn, report, &signature.key())?;
    match cached.as_ref() {
        Some(result) if result.verification && result.outcome == "pass" => {
            return Ok(BaselineResolution::Passed);
        }
        Some(result) if result.verification && result.outcome == "fail" => {}
        Some(result) if result.outcome == "pass" => {
            return request_verification(conn, report, signature, now);
        }
        _ if !observed_failure(conn, report)? => {
            return request_verification(conn, report, signature, now);
        }
        _ => {}
    }
    let machine = cached.as_ref().map(|result| result.machine.as_str());
    if let Some(ticket) = file_repair(conn, target, report, machine, now)? {
        return Ok(BaselineResolution::Repair { ticket });
    }
    request_verification(conn, report, signature, now)
}

struct CachedEvidence {
    outcome: String,
    machine: String,
    verification: bool,
}

/// A fleet run in the hub-owned verification ticket binds the input hash to the commit it tested.
fn cached_evidence(
    conn: &Connection,
    report: &BaselineFailure,
    signature: &str,
) -> Result<Option<CachedEvidence>> {
    Ok(conn
        .query_row(
            "SELECT r.outcome, r.machine, EXISTS (
                 SELECT 1 FROM records b JOIN tickets t ON t.id = b.ticket
                 WHERE b.id = r.record AND b.machine = r.machine AND b.verb = 'test'
                   AND b.family = ?4 AND b.commit_sha = ?5 AND t.created_by = ?6
                   AND json_extract(t.metadata, ?7) = ?8
             ) FROM results r WHERE r.check_name = ?1 AND r.hash = ?2 AND r.platform = ?3
                  AND r.machine NOT GLOB 'cloud-*'",
            params![
                report.key.check.as_str(),
                report.key.hash.as_str(),
                report.key.platform.map_or("", Os::as_str),
                report.key.check.family(),
                report.baseline.as_str(),
                UPKEEP.actor,
                format!("$.{SIGNATURE_KEY}"),
                signature,
            ],
            |row| {
                Ok(CachedEvidence {
                    outcome: row.get(0)?,
                    machine: row.get(1)?,
                    verification: row.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Tip verification also records exact result keys at the commit where the fleet saw them.
fn observed_failure(conn: &Connection, report: &BaselineFailure) -> Result<bool> {
    let rows = conn
        .query_row(
            "SELECT observed_failures, json_extract(failure, '$.checks')
             FROM tips WHERE commit_sha = ?1 AND state != 'verified'",
            [report.baseline.as_str()],
            |row| Ok([row.get::<_, Option<String>>(0)?, row.get(1)?]),
        )
        .optional()?;
    for text in rows.into_iter().flatten().flatten() {
        let keys: Vec<ignite_core::protocol::hub::ResultKey> =
            serde_json::from_str(&text).map_err(|error| StoreError::Invalid(error.to_string()))?;
        if keys.contains(&report.key) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn file_repair(
    conn: &mut Connection,
    target: &BundleTarget,
    failure: &BaselineFailure,
    machine: Option<&str>,
    now: Timestamp,
) -> Result<Option<TicketId>> {
    let baseline = &failure.baseline;
    tips::seen(conn, baseline.as_str(), now)?;
    let good = ignite_git::refs::cached_tip(&target.repo, &target.remote, &target.master)
        .ok()
        .filter(|good| {
            good != baseline
                && ignite_git::refs::is_ancestor(&target.repo, good, baseline).unwrap_or(false)
        });
    let search = if good.is_some() && machine.is_some() {
        None
    } else {
        Some(CulpritSearch::NotRun {
            why: "the hub has no verified ancestor or fleet machine for a historical search"
                .to_owned(),
        })
    };
    let author = Author {
        machine: machine.unwrap_or(UPKEEP.machine),
        ..UPKEEP
    };
    let report = RegressionReport {
        check: failure.key.check.clone(),
        first_bad: baseline.clone(),
        last_good: good.unwrap_or_else(|| baseline.clone()),
        caused_by: None,
        output: format!(
            "Fleet verification confirmed {} at staging {baseline} with input hash {}. \
             The cloud landing reported candidate input hash {}.",
            failure.key.check, failure.key.hash, failure.candidate_hash
        ),
        suspects: Vec::new(),
        platform: failure.key.platform,
        search,
        found_by: FoundBy::Landing,
        detected_at: Some(baseline.clone()),
    };
    let id = if report.search.is_none() {
        regressions::landing::file(
            conn,
            author,
            &LandingRegression {
                report,
                inputs: Vec::new(),
                input_hash: Some(failure.key.hash.clone()),
            },
            now,
        )?
    } else {
        regressions::file(conn, author, &report, now)?.0
    };
    let open = tickets::load(conn, &id)?.is_some_and(|ticket| ticket.status != Status::Closed);
    open.then(|| {
        id.parse()
            .map_err(|error: ignite_core::ids::IdError| StoreError::Invalid(error.to_string()))
    })
    .transpose()
}

fn request_verification(
    conn: &mut Connection,
    report: &BaselineFailure,
    signature: Signature,
    now: Timestamp,
) -> Result<BaselineResolution> {
    let BaselineFailure {
        baseline,
        key,
        candidate_hash,
    } = report;
    let filed = filing::file(conn, UPKEEP, &Filing {
        evidence: signature.diagnostic.clone(),
        signature,
        fields: TicketFields {
            title: Some(format!("Verify staging failure of {}", key.check)),
            body: Some(format!(
                "A cloud landing reproduced this check failure at staging. Verify it independently.\n\n\
                 Run {} on {} at staging commit {baseline}. Its staging input hash is {}. \
                 The cloud landing's candidate input hash is {candidate_hash}.\n\n\
                 Fetch staging. If it has advanced, close this request as superseded. Otherwise, \
                 check out the staging commit in this ticket's clean build tree. Run `ignite test \
                 --rerun` with the check name above as one argument so the hub records the result. \
                 Restore the ticket branch. Close the request after a pass or confirmed failure, \
                 and release it with the reason if the run is inconclusive. The original landing \
                 will read the fleet result on retry.",
                key.check, key.platform.map_or("any supported platform", Os::as_str), key.hash,
            )),
            acceptance: Some("Record the named check's outcome on the stated baseline or confirm that staging superseded it.".to_owned()),
            metadata: Some(BTreeMap::from([("baseline_verification".to_owned(), json!(report))])),
            labels: Some(vec!["needs:fleet".to_owned(), "tier:light".to_owned()]),
            needs_os: Some(key.platform),
            priority: Some(1),
            estimate_minutes: Some(Some(10)),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    }, now)?;
    let ticket = filed
        .ticket
        .parse()
        .map_err(|error: ignite_core::ids::IdError| StoreError::Invalid(error.to_string()))?;
    Ok(BaselineResolution::Verification { ticket })
}
