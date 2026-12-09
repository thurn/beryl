//! `POST /shed`, `POST /stop`, `POST /shed/done`, and what a heartbeat's reply says about the
//! machine's build tickets and the workers to stop (see `ignite_core::protocol::hub::shed` and
//! `ignite_core::protocol::hub::stop`).

use rusqlite::{Connection, TransactionBehavior, params};

use ignite_core::protocol::hub::shed::{BuildHoldings, ShedDone, ShedOrder};
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::hub::{ClaimRecovery, Heartbeat};
use ignite_core::protocol::machine_state::MachineSample;
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;
use ignite_store::hub::{fleet, shed, tickets};

use super::super::{Answer, Request, done, failure, same_machine, sql_failure, store_failure};

/// The machine's build tickets and limit, or `None` when they cannot be counted. A failure
/// must not cost the machine its heartbeat, so it is logged and the next sample tries again.
pub(in crate::routes) fn holdings(
    conn: &Connection,
    beat: &Heartbeat,
    sample: &MachineSample,
    now: Timestamp,
) -> Option<BuildHoldings> {
    let counted = super::super::queue::shed::holdings(
        conn,
        beat.machine.as_str(),
        &sample.pressure,
        f64::from(sample.admit_cores),
        now,
    );
    counted.unwrap_or_else(|error| {
        eprintln!(
            "ignite: build tickets of {} not counted: {error}",
            beat.machine
        );
        None
    })
}

/// Removes and returns the order waiting for the beat's machine.
pub(in crate::routes) fn take_order(conn: &Connection, beat: &Heartbeat) -> Option<ShedOrder> {
    shed::take(conn, beat.machine.as_str()).unwrap_or_else(|error| {
        eprintln!("ignite: shed order for {} not read: {error}", beat.machine);
        None
    })
}

/// Removes and returns the stops waiting for the beat's machine. A failure is logged, and the
/// next heartbeat tries again.
pub(in crate::routes) fn take_stops(conn: &Connection, beat: &Heartbeat) -> Vec<StopOrder> {
    shed::take_stops(conn, beat.machine.as_str()).unwrap_or_else(|error| {
        eprintln!("ignite: stop orders for {} not read: {error}", beat.machine);
        Vec::new()
    })
}

/// Keeps an `ignite pool stop` order for the machine that holds the ticket, until that
/// machine's next heartbeat. The ticket must be in progress with the order's session.
///
/// A cloud session's machine (`cloud-<session>`) sends no heartbeat, so the order alone never
/// reaches it. Its work token and launch code are revoked at once instead, so its later calls to
/// the hub fail and its landing is refused: the push-time emergency check refuses a landing that
/// cannot ask the hub. Before this, a cloud session landed about 35 minutes after an incident
/// commander had stopped it.
pub(in crate::routes) fn stop(
    conn: &mut Connection,
    mut order: StopOrder,
    now: Timestamp,
) -> Answer {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    let ticket = tickets::load(&tx, order.ticket.as_str())
        .map_err(|e| store_failure(&e))?
        .ok_or_else(|| failure(404, &format!("no ticket {}", order.ticket)))?;
    let held_by_session =
        ticket.status == Status::InProgress && ticket.session.as_ref() == Some(&order.session);
    let machine = ticket.machine.filter(|_| held_by_session).ok_or_else(|| {
        failure(
            409,
            &format!(
                "{} is not in progress with {} on any machine",
                order.ticket, order.session
            ),
        )
    })?;
    order.claim = ticket.tree.map(|tree| ClaimRecovery {
        tree,
        version: ticket.version,
    });
    shed::order_stop(&tx, machine.as_str(), &order).map_err(|e| store_failure(&e))?;
    if let Some(cloud) = machine
        .as_str()
        .strip_prefix(super::cloud::CLOUD_MACHINE_PREFIX)
    {
        tx.execute(
            "UPDATE cloud_tokens SET revoked_at = ?3
             WHERE ticket = ?1 AND session = ?2 AND scope IN ('code', 'work')
               AND revoked_at IS NULL",
            params![order.ticket.as_str(), cloud, now.to_string()],
        )
        .map_err(sql_failure)?;
    }
    tx.commit().map_err(sql_failure)?;
    Ok(done())
}

/// Keeps an order for the named machine until its next heartbeat with a sample.
pub(in crate::routes) fn order(conn: &Connection, order: &ShedOrder) -> Answer {
    let machines = fleet::machines(conn).map_err(|e| store_failure(&e))?;
    let wanted = order.machine.as_str();
    let Some(machine) = machines
        .iter()
        .find(|m| m.id == wanted || m.name.eq_ignore_ascii_case(wanted))
    else {
        return Err(failure(
            404,
            &format!("no machine is registered as {wanted}"),
        ));
    };
    shed::order(conn, &machine.id, order).map_err(|e| store_failure(&e))?;
    Ok(done())
}

/// Records what a machine shed in the fleet's recent changes, as the machine that shed.
pub(in crate::routes) fn record(
    conn: &Connection,
    request: &Request,
    shed_done: &ShedDone,
    now: Timestamp,
) -> Answer {
    same_machine(request, &shed_done.machine)?;
    let actor = fleet::name_of(conn, shed_done.machine.as_str())
        .map_err(|e| store_failure(&e))?
        .unwrap_or_else(|| shed_done.machine.to_string());
    shed::record(conn, &actor, &shed_done.summary, now).map_err(|e| store_failure(&e))?;
    Ok(done())
}
