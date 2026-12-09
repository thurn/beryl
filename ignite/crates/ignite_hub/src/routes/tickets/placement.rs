//! The placement test on `POST /batch`: a batch that creates a ticket, or changes what decides
//! where one can go, is refused when no declared machine or the cloud could ever take it
//! ([`crate::routes::dispatch::placeable`]).
//!
//! On 2026-12-09 six tickets sat ready for more than 20 hours while every machine reported "No
//! eligible ticket", because each named, by full path, a file that brought in a macOS-only and
//! a Linux-only check family, and nobody was told. The filer now hears it at once, with the
//! families and the paths or labels behind them, and how to fix it.

use rusqlite::Connection;

use ignite_core::ids::TicketId;
use ignite_core::protocol::tickets::{BatchReply, BatchRequest, Operation};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::fleet_settings;

use crate::routes::dispatch::placeable::Placement;

/// What the refusal tells the filer to do.
const FIXES: &str = "To fix it, name each such file by its file name rather than its path \
                     (dispatch reads only paths), drop or change the OS requirement or the pin, \
                     or split the ticket. To file it anyway for a machine that does not exist \
                     yet, pass --allow-unplaceable.";

/// The refusal of the applied `batch`, or `None` when every ticket it created or changed in a
/// way that moves it (its body, acceptance, labels, `needs_os` or parent) can be placed. With
/// `allow`, each unplaceable ticket is noted in the fleet change log instead of refused.
pub(super) fn check(
    conn: &Connection,
    batch: &BatchRequest,
    reply: &BatchReply,
    actor: &str,
    allow: bool,
    now: Timestamp,
) -> Result<Option<String>> {
    let mut checked: Vec<&TicketId> = Vec::new();
    for (operation, result) in batch.ops.iter().zip(&reply.results) {
        if moves(operation) && !checked.contains(&&result.id) {
            checked.push(&result.id);
        }
    }
    if checked.is_empty() {
        return Ok(None);
    }
    let placement = Placement::load(conn, now)?;
    if placement.declares_nothing() {
        // A hub that knows no machine and no cloud yet has nothing to judge against.
        return Ok(None);
    }
    let mut refused = Vec::new();
    for id in checked {
        if let Some(reason) = placement.refusal(conn, id, now)? {
            if allow {
                let summary = format!("{id} filed with --allow-unplaceable: {reason}");
                fleet_settings::note(conn, actor, &summary, now)?;
            } else {
                refused.push(format!("{id}: {reason}."));
            }
        }
    }
    Ok((!refused.is_empty()).then(|| {
        format!(
            "No machine could ever take this ticket.\n{}\n{FIXES}",
            refused.join("\n")
        )
    }))
}

/// Why no declared machine or the cloud could ever take the ticket `id`, for `GET /tickets/<id>`
/// on a ready ticket, or `None` when one could or the hub declares nothing to judge against.
pub(super) fn ready_refusal(
    conn: &Connection,
    id: &TicketId,
    now: Timestamp,
) -> Result<Option<String>> {
    let placement = Placement::load(conn, now)?;
    if placement.declares_nothing() {
        return Ok(None);
    }
    placement.refusal(conn, id, now)
}

/// Whether the operation creates a ticket or changes what decides where it can go.
fn moves(operation: &Operation) -> bool {
    match operation {
        Operation::Create { .. } => true,
        Operation::Update {
            set,
            add_labels,
            remove_labels,
            ..
        } => {
            !add_labels.is_empty()
                || !remove_labels.is_empty()
                || set.as_ref().is_some_and(|set| {
                    set.body.is_some()
                        || set.acceptance.is_some()
                        || set.labels.is_some()
                        || set.needs_os.is_some()
                        || set.parent.is_some()
                })
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
