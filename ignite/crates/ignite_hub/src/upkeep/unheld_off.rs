//! Files a regression ticket for each switched-off regression check that no open ticket holds.
//!
//! Only a landing switches a check back on: its gate runs the check while it is off, and the
//! hub switches it on when the landing is pushed, provided the landing's ticket holds the
//! check's open regression (`switch_on_fixed` in the dispatch routes). A switched-off check
//! with no such ticket stays off until someone notices. A rollout instruction-count check
//! stayed off for six days that way: its regression ticket closed while the check was off, and
//! upkeep also switched off two other checks that had no ticket at all. Tip verification never
//! ran any of them.
//!
//! - A check is held when its row in `regressions` is open on a ticket that is not closed, or
//!   when its flaky or remedy ticket (`check_state::flaky_ticket`) is not closed. A check whose
//!   regression was retired was deleted, so it needs no ticket.
//! - The new ticket gets the check's row in `regressions`, so that the gate of its landing runs
//!   the check and the hub switches it on. A check that had no row gets one whose first bad and
//!   last good commits are the newest tip, the earliest commit known to be missing the check.
//! - The ticket is P1, not P0 like a failing check's: a switched-off check does not hold
//!   `master` back.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::json;

use ignite_core::config::Os;
use ignite_core::protocol::tickets::{BatchRequest, Operation, Status, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::{check_state, tickets, tips};
use ignite_store::{Result, StoreError};

use super::filing::UPKEEP;
use super::regressions::ADDED_KEY;

/// Files a ticket for each unheld switched-off regression check and returns the tickets.
pub(super) fn file(conn: &mut Connection, now: Timestamp) -> Result<Vec<String>> {
    let mut filed = Vec::new();
    for check in unheld(conn, None)? {
        let mut tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A landing or a regression report may have given the check a ticket since the scan.
        if unheld(&tx, Some(&check))?.is_empty() {
            continue;
        }
        if let Some(ticket) = file_one(&mut tx, &check, now)? {
            tx.commit()?;
            filed.push(ticket);
        }
    }
    Ok(filed)
}

/// The switched-off regression checks that no open ticket holds, or only `only` if it is one.
fn unheld(conn: &Connection, only: Option<&str>) -> Result<Vec<String>> {
    let mut select = conn.prepare(
        "SELECT c.name FROM checks c
         WHERE c.kind = 'regression' AND c.state = 'off' AND (?4 IS NULL OR c.name = ?4)
           AND NOT EXISTS (
             SELECT 1 FROM regressions r LEFT JOIN tickets t ON t.id = r.ticket
             WHERE r.check_name = c.name
               AND (r.state = ?3 OR (r.state IN (?1, ?2) AND t.status != 'closed')))
         ORDER BY c.name",
    )?;
    let names = select
        .query_map(
            params![tips::OPEN, tips::REOPENED, tips::RETIRED, only],
            |row| row.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut unheld = Vec::new();
    for name in names {
        let held_as_flaky = match check_state::flaky_ticket(conn, &name)? {
            Some(ticket) => {
                tickets::load(conn, &ticket)?.is_some_and(|t| t.status != Status::Closed)
            }
            None => false,
        };
        if !held_as_flaky {
            unheld.push(name);
        }
    }
    Ok(unheld)
}

/// Files the ticket for `check` and points its regression at it. `None` when the hub has seen
/// no tip, so a check with no regression has no commit to record.
fn file_one(tx: &mut Transaction<'_>, check: &str, now: Timestamp) -> Result<Option<String>> {
    let platform: Option<Option<String>> = tx
        .query_row(
            "SELECT platform FROM regressions WHERE check_name = ?1",
            [check],
            |row| row.get(0),
        )
        .optional()?;
    let newest_tip: Option<String> = if platform.is_some() {
        None
    } else {
        let tip = tx
            .query_row(
                "SELECT commit_sha FROM tips ORDER BY seen DESC, commit_sha DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if tip.is_none() {
            return Ok(None);
        }
        tip
    };
    let needs_os = platform.flatten().and_then(|name| {
        [Os::Macos, Os::Windows, Os::Linux]
            .into_iter()
            .find(|os| os.as_str() == name)
    });
    let switch: Option<(String, String, String)> = tx
        .query_row(
            "SELECT actor, at, note FROM check_state_changes
             WHERE check_name = ?1 AND state = 'off' ORDER BY id DESC LIMIT 1",
            [check],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let family = check.split_once(':').map_or(check, |(family, _)| family);
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops: vec![Operation::Create {
            fields: TicketFields {
                title: Some(format!("Regression: {check} is switched off")),
                status: Some(Status::Open),
                body: Some(body(check, switch.as_ref())),
                ticket_type: Some(TicketType::Bug),
                priority: Some(1),
                labels: Some(vec!["regression".to_owned(), format!("check:{family}")]),
                metadata: Some(BTreeMap::from([(
                    ADDED_KEY.to_owned(),
                    json!(now.to_string()),
                )])),
                needs_os: Some(needs_os),
                fallback: Some(true),
                ..TicketFields::default()
            },
            parent: None,
            deps: Vec::new(),
            request_key: Some(format!(
                "unheld-off:{check}:{}",
                switch.as_ref().map_or("", |(_, at, _)| at.as_str())
            )),
        }],
    };
    let ticket = match batch::apply_automatic_in(tx, &request, UPKEEP.actor, UPKEEP.machine, now)? {
        BatchOutcome::Applied(reply) => reply.results[0].id.to_string(),
        BatchOutcome::Conflict(conflict) => {
            return Err(StoreError::Rejected(format!(
                "filing a ticket for switched-off {check} conflicted at operation {}",
                conflict.failed
            )));
        }
    };
    match newest_tip {
        None => tx.execute(
            "UPDATE regressions SET ticket = ?2, state = ?3, landing_attribution = NULL
             WHERE check_name = ?1",
            params![check, ticket, tips::OPEN],
        )?,
        Some(tip) => tx.execute(
            "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state, platform)
             VALUES (?1, ?2, ?3, ?3, ?4, '')",
            params![check, ticket, tip, tips::OPEN],
        )?,
    };
    Ok(Some(ticket))
}

fn body(check: &str, switch: Option<&(String, String, String)>) -> String {
    let switched = match switch {
        Some((actor, at, note)) if note.trim().is_empty() => {
            format!("{actor} switched {check} off at {at}.")
        }
        Some((actor, at, note)) => format!("{actor} switched {check} off at {at}: {note}"),
        None => format!("{check} is switched off, and no record says who switched it off."),
    };
    format!(
        "{switched}\n\nNo open ticket held the check, so nothing would ever switch it back on, \
         and tip verification does not run it while it is off. Fix the check, or delete it. Do \
         not switch it on yourself: `ignite land` runs it in this ticket's gate while it is off \
         and switches it on once the landing is pushed, and a landing that deletes it retires \
         it."
    )
}
