//! An incident ticket for a person when Ignite reaches its limit on filing tickets by itself.
//!
//! The store refuses an automatic root ticket once [`ROOTS_PER_HOUR`] were filed in the past
//! hour (`ignite_store::hub::batch::automatic`). The refused step only logs an error, and the
//! tickets that were filed may all look reasonable on their own. On 2026-12-02 one upkeep pass
//! filed 811 tickets, and the operator found out from the dashboard. [`file`] runs each pass
//! and, while the limit is reached, files one P0 ticket labeled `incident` and `needs:person`.
//! The ticket counts the past hour's tickets by who filed them and lists their titles. Incident
//! tickets are exempt from the limit, so this ticket can always be filed. Later passes in the
//! same hour leave it alone, and each later hour at the limit adds one comment. A person closes
//! it: nothing closes it by itself, because the cause is a step that files too much, and that
//! needs a fix.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rusqlite::Connection;

use ignite_core::protocol::tickets::{INCIDENT_LABEL, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::batch::automatic::{self, ROOTS_PER_HOUR};

use super::filing::{self, Filed, Filing, UPKEEP};
use super::signature::Signature;

/// The signature category of the ticket. Its subject is always [`SUBJECT`].
pub const CATEGORY: &str = "filing-limit";

const SUBJECT: &str = "automatic-tickets";

/// How many titles the ticket lists.
const TITLES: usize = 20;

/// Files or updates the incident ticket when Ignite filed [`ROOTS_PER_HOUR`] tickets on its own
/// in the past hour.
pub fn file(conn: &mut Connection, now: Timestamp) -> Result<Vec<Filed>> {
    let recent = automatic::recent_roots(conn, now)?;
    if recent.len() < ROOTS_PER_HOUR {
        return Ok(Vec::new());
    }
    let mut by_filer: BTreeMap<&str, usize> = BTreeMap::new();
    for root in &recent {
        *by_filer.entry(root.created_by.as_str()).or_default() += 1;
    }
    let mut body = format!(
        "Ignite filed {count} tickets on its own in the hour before {now}, and the limit is \
         {ROOTS_PER_HOUR}. The store refuses further automatic tickets until the hour's count \
         falls below the limit, so a step that found something to file may have filed nothing. \
         The hub log names each refused step.\n\nFiled by:\n",
        count = recent.len(),
    );
    for (filer, count) in &by_filer {
        let _ = writeln!(body, "- {filer}: {count}");
    }
    body.push_str("\nTickets:\n");
    for root in recent.iter().take(TITLES) {
        let _ = writeln!(body, "- {}: {}", root.id, root.title);
    }
    if recent.len() > TITLES {
        let _ = writeln!(body, "- and {} more", recent.len() - TITLES);
    }
    body.push_str(
        "\nWhat to do: find the step that filed most of them. Make it group its findings onto \
         one ticket, as the regression filer does, or fix the fault it keeps finding. Close the \
         tickets it filed in error, then close this one.",
    );
    let filing = Filing {
        signature: Signature::of_subject(SUBJECT, CATEGORY),
        // One sighting per hour, so that a limit held for hours adds a comment an hour.
        evidence: now.to_string()[..13].to_owned(),
        fields: TicketFields {
            title: Some("Ignite reached its limit on filing tickets by itself".to_owned()),
            body: Some(body),
            ticket_type: Some(TicketType::Bug),
            priority: Some(0),
            labels: Some(vec![INCIDENT_LABEL.to_owned(), "needs:person".to_owned()]),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: true,
        person: false,
    };
    Ok(vec![filing::file(conn, UPKEEP, &filing, now)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upkeep::filing::Change;
    use ignite_core::protocol::tickets::{BatchRequest, Operation, Status};
    use ignite_store::StoreError;
    use ignite_store::hub::batch::{self, BatchOutcome};
    use ignite_store::hub::{self, tickets};

    fn at(minutes: f64) -> Timestamp {
        Timestamp::parse("2026-12-02T03:00:00Z")
            .unwrap()
            .plus_seconds(minutes * 60.0)
    }

    /// One automatic create, as an upkeep step that skips the filing helpers would send it.
    fn create(conn: &mut Connection, title: &str, now: Timestamp) -> Result<String> {
        let request = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Create {
                fields: TicketFields {
                    title: Some(title.to_owned()),
                    ticket_type: Some(TicketType::Bug),
                    ..TicketFields::default()
                },
                parent: None,
                deps: Vec::new(),
                request_key: None,
            }],
        };
        match batch::apply_automatic(conn, &request, "ignite-upkeep", "", now)? {
            BatchOutcome::Applied(reply) => Ok(reply.results[0].id.to_string()),
            BatchOutcome::Conflict(conflict) => panic!("conflict: {conflict:?}"),
        }
    }

    #[test]
    fn a_step_filing_fifty_tickets_files_the_limit_and_one_incident() {
        let mut conn = hub::open_in_memory().unwrap();
        let mut filed = 0;
        let mut refused = 0;
        for n in 0..50 {
            match create(&mut conn, &format!("Finding {n}"), at(1.0)) {
                Ok(_) => filed += 1,
                Err(StoreError::Rejected(why)) => {
                    assert!(why.contains("limit is 20"), "{why}");
                    refused += 1;
                }
                Err(error) => panic!("{error}"),
            }
        }
        assert_eq!((filed, refused), (ROOTS_PER_HOUR, 50 - ROOTS_PER_HOUR));

        let first = file(&mut conn, at(2.0)).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].change, Change::Created);
        let incident = tickets::load(&conn, &first[0].ticket).unwrap().unwrap();
        assert!(incident.id.as_str().starts_with('I'), "{}", incident.id);
        assert_eq!(incident.status, Status::Open);
        assert_eq!(incident.priority, 0);
        assert!(
            incident.body.contains("- ignite-upkeep: 20"),
            "{}",
            incident.body
        );

        let again = file(&mut conn, at(3.0)).unwrap();
        assert_eq!(
            (again[0].ticket.as_str(), again[0].change),
            (first[0].ticket.as_str(), Change::Unchanged),
            "a later pass in the same hour files nothing new"
        );
    }

    #[test]
    fn the_limit_counts_only_the_past_hour_and_files_nothing_below_it() {
        let mut conn = hub::open_in_memory().unwrap();
        for n in 0..ROOTS_PER_HOUR {
            create(&mut conn, &format!("Old finding {n}"), at(0.0)).unwrap();
        }
        assert!(create(&mut conn, "Refused", at(30.0)).is_err());
        assert!(file(&mut conn, at(61.0)).unwrap().is_empty());
        create(&mut conn, "An hour later", at(61.0)).unwrap();
    }
}
