//! Pin and model label resolution for dispatch, including the fallback for work holding master
//! back.

use std::collections::HashSet;

use rusqlite::Connection;

use ignite_core::pins::Pins;
use ignite_core::protocol::tickets::{REVERTED_KEY, Ticket};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::{fleet, pins};

/// A blocker pinned to a machine can run elsewhere after half an hour of silence.
const FALLBACK_SECONDS: f64 = 30.0 * 60.0;

/// Give the original worker ten minutes to resume the transcript. The machine may still be
/// reporting when no suitable worker can start, for example when the provider is on a usage hold.
const BUSY_FALLBACK_SECONDS: f64 = 10.0 * 60.0;

/// Resolve inherited pins and the temporary routing to a culprit's transcript.
pub(super) fn effective(
    conn: &Connection,
    ticket: &Ticket,
    heard: &HashSet<String>,
    now: Timestamp,
) -> Result<Pins> {
    if let Some(affinity) = crate::upkeep::culprit_affinity::affinity(ticket)
        && ticket.labels.contains(&affinity.machine_label)
        && let Some(machine) = affinity.machine_label.strip_prefix("machine:")
    {
        let reverted = ticket.metadata.contains_key(REVERTED_KEY);
        let temporary_label =
            (reverted && affinity.added_label).then_some(affinity.machine_label.as_str());
        let mut pins = pins::of_excluding(conn, ticket.id.as_str(), temporary_label)?;
        let live = heard.contains(&machine.to_ascii_lowercase())
            && (!(ticket.fallback || reverted)
                || now.seconds_since(ready_since(conn, ticket)?) < BUSY_FALLBACK_SECONDS);
        if reverted {
            if live
                && pins.admits_machine(machine)
                && pins.admits_provider(&affinity.landing.provider)
            {
                pins.machine = Some(machine.to_owned());
                pins.provider = Some(affinity.landing.provider);
            }
            return Ok(pins);
        }
        if live {
            pins.machine = Some(machine.to_owned());
            pins.provider = Some(affinity.landing.provider);
        } else {
            // The machine is silent, or busy past `BUSY_FALLBACK_SECONDS` while `master` waits.
            // The transcript stays on the original machine. Any fallback worker starts fresh.
            pins.machine = None;
        }
        return Ok(pins);
    }
    let mut pins = pins::of(conn, ticket.id.as_str())?;
    if ticket.fallback
        && pins
            .machine
            .as_ref()
            .is_some_and(|name| !heard.contains(&name.to_ascii_lowercase()))
    {
        pins.machine = None;
    }
    Ok(pins)
}

/// Adds the `tier:` and `effort:` labels `ticket` inherits from its nearest ancestor with one,
/// for each kind it has no label of its own. Every check of a ready ticket's tier (which worker
/// runs its model, which provider's table has it) then reads the tier the worker will use.
pub(super) fn add_inherited_model_labels(conn: &Connection, ticket: &mut Ticket) -> Result<()> {
    pins::model_labels(conn, ticket.id.as_str())?.add_missing_to(&mut ticket.labels);
    Ok(())
}

/// When the ticket was last released or reopened, or when it was created. Reopening a
/// landing leaves its previous claim time in place, so look for the status change too.
fn ready_since(conn: &Connection, ticket: &Ticket) -> Result<Timestamp> {
    let released: Option<String> = conn.query_row(
        "SELECT max(at) FROM history WHERE ticket = ?1 \
         AND (json_type(change, '$.claimed_at[1]') = 'null' \
              OR (json_extract(change, '$.status[0]') = 'closed' \
                  AND json_extract(change, '$.status[1]') = 'open'))",
        [ticket.id.as_str()],
        |row| row.get(0),
    )?;
    Ok(released
        .and_then(|at| at.parse::<Timestamp>().ok())
        .map_or(ticket.created_at, |at| at.max(ticket.created_at)))
}

/// The names, in lower case, of the machines the hub heard from in the last
/// [`FALLBACK_SECONDS`].
pub(super) fn heard_machines(conn: &Connection, now: Timestamp) -> Result<HashSet<String>> {
    Ok(fleet::machines(conn)?
        .into_iter()
        .filter(|machine| {
            machine
                .last_seen
                .parse::<Timestamp>()
                .is_ok_and(|seen| now.seconds_since(seen) < FALLBACK_SECONDS)
        })
        .map(|machine| machine.name.to_ascii_lowercase())
        .collect())
}

pub(super) fn allows_continuation(
    conn: &Connection,
    ticket: &ignite_core::dispatch::ReadyTicket,
    machine: &ignite_core::ids::MachineId,
    name: &str,
    app: &str,
) -> Result<bool> {
    if !ticket.pins.admits_machine(name) || !ticket.pins.admits_provider(app) {
        return Ok(false);
    }
    if !ticket.needs.is_empty() {
        let offers = super::super::families::routing::Routing::load(conn)?.offers(name);
        if ticket.unmet_need(offers.as_deref()).is_some() {
            return Ok(false);
        }
    }
    if ticket.needs_os.is_none() && ticket.families.is_empty() {
        return Ok(true);
    }
    Ok(fleet::dispatch_capabilities(conn, machine.as_str())?
        .is_some_and(|(_, os, families)| ticket.platform_fits(os, &families)))
}
