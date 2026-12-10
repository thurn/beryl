//! Continuing the CLI session that last held a ticket when the ticket is offered again.
//!
//! Seen on 2026-12-09: a justiciar ticket for a landings freeze was worked by six Claude
//! sessions in two and a half hours. The justiciar procedure parks the ticket while a tip round
//! verifies, and a landing under it releases it while `master` is behind, so the ticket was
//! offered again and again. Every offer started a new session, which read the guide, the status
//! and the ticket's comments from scratch, and two of them reached the same conclusion about
//! the same revert.
//!
//! So when a CLI session gives a ticket back without closing it, the hub records the session,
//! machine and provider as the ticket's [`LastHolder`]. Dispatch (`routes::dispatch_pins`) pins
//! the ticket to that machine and provider for the same ten minutes it gives a culprit's
//! transcript, and names the session in the reservation, so the daemon continues the session
//! and its transcript. After the ten minutes, or while the machine is silent, any machine may
//! start it fresh.

use rusqlite::{Connection, OptionalExtension};
use serde_json::json;

use ignite_core::ids::{MachineId, SessionId};
use ignite_core::protocol::hub::{LAST_HOLDER_KEY, LastHolder};
use ignite_core::protocol::tickets::{
    CLI_LANDING_KEY, CliLanding, Operation, Ticket, cli_provider,
};
use ignite_store::Result;

use crate::routes::dispatch::CLOUD_MACHINE_PREFIX;

/// The ticket's recorded last holder, if any.
pub fn of(ticket: &Ticket) -> Option<LastHolder> {
    serde_json::from_value(ticket.metadata.get(LAST_HOLDER_KEY)?.clone()).ok()
}

/// The holder to record for `session` on `machine`, which holds `ticket` now, or `None` for a
/// session the daemon does not run as CLI turns, or one in the cloud, whose container is gone
/// once the session ends. The provider is the one the claim recorded, or else the one the
/// session's ID names.
pub fn holding(
    conn: &Connection,
    ticket: &Ticket,
    session: &SessionId,
    machine: &MachineId,
) -> Result<Option<LastHolder>> {
    let Some(named) = cli_provider(session) else {
        return Ok(None);
    };
    if machine.as_str().starts_with(CLOUD_MACHINE_PREFIX) {
        return Ok(None);
    }
    let claimed: Option<String> = conn
        .query_row(
            "SELECT provider FROM tickets WHERE id = ?1",
            [ticket.id.as_str()],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    // A landing clears the claim's provider and records it in `cli_landing` instead.
    let landed = ticket
        .metadata
        .get(CLI_LANDING_KEY)
        .and_then(|value| serde_json::from_value::<CliLanding>(value.clone()).ok())
        .filter(|landing| landing.machine == *machine)
        .map(|landing| landing.provider);
    Ok(Some(LastHolder {
        session: session.clone(),
        machine: machine.clone(),
        name: super::machines::name(conn, machine.as_str())?.to_ascii_lowercase(),
        provider: claimed.or(landed).unwrap_or_else(|| named.to_owned()),
    }))
}

/// The operation that records `holder` as `ticket`'s last holder, or forgets an older one when
/// `holder` is `None`; `None` when there is nothing to change.
pub fn update(ticket: &Ticket, holder: Option<&LastHolder>) -> Option<Operation> {
    let (set_meta, unset_meta) = match holder {
        Some(holder) => (
            [(LAST_HOLDER_KEY.to_owned(), json!(holder))].into(),
            Vec::new(),
        ),
        None if ticket.metadata.contains_key(LAST_HOLDER_KEY) => (
            std::collections::BTreeMap::new(),
            vec![LAST_HOLDER_KEY.to_owned()],
        ),
        None => return None,
    };
    Some(Operation::Update {
        id: ticket.id.to_string(),
        set: None,
        add_labels: Vec::new(),
        remove_labels: Vec::new(),
        set_meta,
        unset_meta,
    })
}
