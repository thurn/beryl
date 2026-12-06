//! Holds that `ignite release --hold-until` puts on a released ticket, so the pool is not
//! offered it until a time passes or the landings freeze ends.
//!
//! Without a hold, a ticket goes back to `open` and the next idle worker may claim it at once.
//! In December 2026 the operator told a worker to stop because its ticket could not land while
//! the landings freeze held; the worker released it, another worker claimed it 51 seconds later
//! and ran about five more machine-hours of checks on a ticket that still could not land.
//!
//! Both holds are the ticket's `defer_until`, which readiness already honours (rule 1 of
//! `ignite_core::ready`), so neither dispatch nor `ignite ticket ready` offers a held ticket:
//!
//! - A hold until a time sets `defer_until` to that time.
//! - A hold until the freeze ends sets `defer_until` to when the emergency in force lapses
//!   (`Emergency::expires_at`) and marks the ticket with [`HOLD_FREEZE`]. Upkeep renews the
//!   freeze on every pass, so [`sync`] moves each marked ticket's `defer_until` along with it,
//!   and once no emergency refuses the ticket's landing, it clears `defer_until` and the mark.
//!   If upkeep stops running, the hold still ends when the emergency it copied lapses.
//!
//! A release with `--hold-until freeze` while no emergency refuses the ticket's landing holds
//! nothing, and its comment says so.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::Value;

use ignite_core::protocol::emergency::Emergency;
use ignite_core::protocol::hub::ReleaseHold;
use ignite_core::protocol::tickets::{BatchRequest, Operation, Ticket, TicketFields};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{batch, emergency, tickets};

use super::filing::UPKEEP;

/// The ticket metadata key that marks a `defer_until` as a hold until the freeze ends.
pub const HOLD_FREEZE: &str = "hold_freeze";

/// The hold a release starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// The ticket's new `defer_until`.
    pub until: Timestamp,
    /// Whether the hold lasts until the freeze ends rather than until `until`.
    pub freeze: bool,
}

impl Held {
    /// What the release's comment says about the hold.
    pub fn describe(held: Option<Self>, asked: Option<ReleaseHold>) -> Option<String> {
        match (held, asked) {
            (Some(Held { freeze: true, .. }), _) => {
                Some("Held until the landings freeze ends.".to_owned())
            }
            (Some(Held { until, .. }), _) => Some(format!("Held until {until}.")),
            (None, Some(ReleaseHold::Freeze)) => Some(
                "Not held: no emergency refuses this ticket's landing, so the pool may take it."
                    .to_owned(),
            ),
            (None, _) => None,
        }
    }
}

/// The emergency in force that refuses `ticket`'s landing, if any. Both scopes refuse
/// landings, except for the emergency's own ticket and the tickets it allows to land.
fn refusing(freeze: Option<&Emergency>, ticket: &Ticket) -> Option<Timestamp> {
    freeze
        .filter(|e| e.refuses_landing(None, Some(&ticket.id)))
        .map(Emergency::expires_at)
}

/// The hold that `asked` puts on `ticket` at `now`, or why it is refused.
pub fn begin(
    conn: &Connection,
    ticket: &Ticket,
    asked: Option<ReleaseHold>,
    now: Timestamp,
) -> std::result::Result<Option<Held>, String> {
    match asked {
        None => Ok(None),
        Some(ReleaseHold::Until(until)) if until <= now => Err(format!(
            "--hold-until {until} has already passed; name a later time"
        )),
        Some(ReleaseHold::Until(until)) => Ok(Some(Held {
            until,
            freeze: false,
        })),
        Some(ReleaseHold::Freeze) => {
            let freeze = emergency::in_force(conn, now).map_err(|e| e.to_string())?;
            Ok(refusing(freeze.as_ref(), ticket).map(|until| Held {
                until,
                freeze: true,
            }))
        }
    }
}

/// Moves each freeze hold along with the emergency in force, and ends the holds of tickets
/// whose landing no emergency refuses any more. Returns how many holds ended.
pub fn sync(conn: &mut Connection, now: Timestamp) -> Result<usize> {
    let ids: Vec<String> = conn
        .prepare(
            "SELECT id FROM tickets WHERE status = 'open' \
             AND json_extract(metadata, '$.hold_freeze') IS NOT NULL ORDER BY id",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if ids.is_empty() {
        return Ok(0);
    }
    let freeze = emergency::in_force(conn, now)?;
    let mut ops = Vec::new();
    let mut ended = 0;
    for id in ids {
        let Some(ticket) = tickets::load(conn, &id)? else {
            continue;
        };
        let holding = ticket.defer_until.is_some_and(|until| until >= now);
        let (defer_until, unmark) = match refusing(freeze.as_ref(), &ticket) {
            // Someone cleared or changed the deferral, or it lapsed: only the mark is left.
            _ if !holding => (None, true),
            Some(until) if ticket.defer_until == Some(until) => continue,
            Some(until) => (Some(Some(until)), false),
            None => {
                ended += 1;
                ops.push(Operation::Comment {
                    id: id.clone(),
                    text: "The landings freeze ended, so the hold from \
                           `ignite release --hold-until freeze` ended too."
                        .to_owned(),
                });
                (Some(None), true)
            }
        };
        ops.push(Operation::Update {
            id,
            set: Some(TicketFields {
                defer_until,
                ..TicketFields::default()
            }),
            add_labels: Vec::new(),
            remove_labels: Vec::new(),
            set_meta: BTreeMap::default(),
            unset_meta: if unmark {
                vec![HOLD_FREEZE.to_owned()]
            } else {
                Vec::new()
            },
        });
    }
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops,
    };
    batch::apply(conn, &request, UPKEEP.actor, UPKEEP.machine, now)?;
    Ok(ended)
}

/// The metadata a release writes for `held`: the mark for a freeze hold, and the removal of
/// an old mark otherwise.
pub fn metadata(ticket: &Ticket, held: Option<Held>) -> (Option<(String, Value)>, Option<String>) {
    if held.is_some_and(|held| held.freeze) {
        (Some((HOLD_FREEZE.to_owned(), Value::Bool(true))), None)
    } else if ticket.metadata.contains_key(HOLD_FREEZE) {
        (None, Some(HOLD_FREEZE.to_owned()))
    } else {
        (None, None)
    }
}
