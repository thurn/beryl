//! `POST /fleet/cloud/launch` on the private listener, which `ignite fleet cloud launch
//! <ticket>` sends: it reserves one named ticket for the cloud pseudo-machine whatever the
//! fleet's cloud policy says, so that the operator can try the cloud on a known ticket before
//! turning it on. The launcher's next `POST /next` with `cloud: true` is given the reservation
//! before the policy is read (see `dispatch_cloud.rs`), and turns it into a session as it does
//! one from dispatch.
//!
//! The ticket must be one dispatch could send to the cloud: open and ready, neither claimed nor
//! reserved, needing no capability that `[pool.cloud] offers` lacks, and changing no file whose
//! check families the cloud does not run: those that do not run on Linux and those that
//! `[pool.cloud] skips` names. A ticket that names a file matching `[pool.cloud] refuse_paths`,
//! or whose saved branch changes one, is refused, with the file. Only the operator, an incident
//! commander, a justiciar, a worker on a graph-repair ticket or a vizier round may ask. A
//! graph-repair worker follows the justiciar guide, and launching a ticket pinned to the cloud is
//! how it unblocks an epic waiting on one.
//!
//! The request may name the provider to start the session with ([`CloudProvider`], Claude when
//! it names none). For Codex, `[pool.cloud.codex]` must name a driver this Ignite can run, or
//! the answer is 503. The reservation keeps the provider, so that only a launcher that offers it
//! is given the ticket and only a session of that provider is minted a code and registered.

use rusqlite::{Connection, TransactionBehavior};
use serde_json::json;

use ignite_core::config::{CloudPool, Os};
use ignite_core::dispatch::{CloudFitRefusal, ReadyTicket, TicketKind};
use ignite_core::ids::{MachineId, TicketId};
use ignite_core::protocol::cloud::{
    CloudLaunchWait, CloudManualLaunch, CloudManualLaunched, CloudProvider, MANUAL_LAUNCH_ROUTE,
    format_holding_sessions,
};
use ignite_core::protocol::emergency::has_emergency_label;
use ignite_core::protocol::tickets::{
    BatchRequest, GRAPH_REPAIR_LABEL, Operation, Status, VIZIER_LABEL,
};
use ignite_core::time::Timestamp;
use ignite_store::hub::{batch, cloud_launches, fleet, fleet_settings, tickets};
use ignite_store::{Result, StoreError};

use super::families::routing::{CLOUD_MACHINE, Routing};
use super::{Answer, Request, Response, failure, sql_failure, store_failure};

/// Answers [`MANUAL_LAUNCH_ROUTE`], or `None` for any other path.
pub fn handle(conn: &mut Connection, request: &Request, now: Timestamp) -> Option<Response> {
    if request.path != MANUAL_LAUNCH_ROUTE {
        return None;
    }
    if request.method != "POST" {
        return Some(failure(405, "use POST for this route"));
    }
    Some(launch(conn, request, now).unwrap_or_else(|refusal| refusal))
}

fn launch(conn: &mut Connection, request: &Request, now: Timestamp) -> Answer {
    let Some(writer) = &request.writer else {
        return Err(failure(401, "Missing or unknown token"));
    };
    let body: CloudManualLaunch = super::body(request)?;
    let ticket = super::canonical(conn, &body.ticket)?;
    let mut tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    fleet::lapse(&tx, now).map_err(|e| store_failure(&e))?;
    if let Err(refusal) = may_launch(&tx, &writer.actor).map_err(|e| store_failure(&e))? {
        return Err(failure(403, &refusal));
    }
    let routing = Routing::load(&tx).map_err(|e| store_failure(&e))?;
    let Some(cloud) = &routing.cloud else {
        return Err(failure(404, "no [pool.cloud] is configured"));
    };
    if cloud.listener.is_none() {
        return Err(failure(
            409,
            "[pool.cloud] names no listener, so no cloud session could reach the hub",
        ));
    }
    if body.provider == CloudProvider::Codex
        && let Err(reason) = cloud.codex_driver()
    {
        return Err(failure(
            503,
            &format!("Codex sessions are unavailable: {reason}"),
        ));
    }
    if let Some(refusal) =
        refusal(&tx, &ticket, &routing, cloud, body.provider, now).map_err(|e| store_failure(&e))?
    {
        return Err(failure(409, &refusal));
    }
    let policy = fleet_settings::settings(&tx)
        .map_err(|e| store_failure(&e))?
        .cloud();
    if policy.max_sessions == 0 {
        return Err(failure(409, "the cloud's cap is 0 sessions, so none start"));
    }
    let machine = MachineId::new(CLOUD_MACHINE).map_err(|e| failure(500, &e.to_string()))?;
    let reservation =
        cloud_launches::reserve(&tx, &ticket, &machine, body.provider, &writer.actor, now)
            .map_err(|e| store_failure(&e))?;
    let open = super::machines::cloud::open_sessions(&tx, now).map_err(|e| store_failure(&e))?;
    let waiting = if u32::try_from(open.len()).unwrap_or(u32::MAX) >= policy.max_sessions {
        cloud_launches::mark_waited(&tx, &ticket).map_err(|e| store_failure(&e))?;
        let queue = cloud_launches::waiting_queue(&tx, CLOUD_MACHINE, now)
            .map_err(|e| store_failure(&e))?;
        let position = queue
            .iter()
            .position(|item| item.ticket == ticket)
            .map_or(1, |index| u32::try_from(index + 1).unwrap_or(u32::MAX));
        let on = match body.provider {
            CloudProvider::Claude => "",
            CloudProvider::Codex => " on codex",
        };
        let comment = format!(
            "Cloud launch{on} is waiting behind the session cap (position {position} in queue; held by {}).",
            format_holding_sessions(&open)
        );
        let batch = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Comment {
                id: ticket.to_string(),
                text: comment,
            }],
        };
        batch::apply_in(&mut tx, &batch, &writer.actor, CLOUD_MACHINE, now)
            .map_err(|e| store_failure(&e))?;
        Some(CloudLaunchWait {
            position,
            holding: open,
        })
    } else {
        None
    };
    tx.commit().map_err(sql_failure)?;
    Ok(Response::json(
        200,
        &json!(CloudManualLaunched {
            ticket,
            expires_at: reservation.expires_at,
            provider: body.provider,
            waiting,
        }),
    ))
}

/// Whether `actor` may launch a ticket in the cloud: the operator, whose request comes from no
/// session holding a ticket, or a session that holds an in-progress incident, justiciar,
/// graph-repair or vizier ticket. A worker on an ordinary ticket may not.
fn may_launch(conn: &Connection, actor: &str) -> Result<std::result::Result<(), String>> {
    let mut statement = conn.prepare_cached(
        "SELECT labels FROM tickets
         WHERE status = 'in_progress' AND (assignee = ?1 OR session = ?1)",
    )?;
    let held = statement
        .query_map([actor], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut emergency = held.is_empty();
    for labels in held {
        let labels: Vec<String> = serde_json::from_str(&labels)
            .map_err(|error| StoreError::Invalid(format!("ticket labels: {error}")))?;
        emergency |= has_emergency_label(&labels)
            || labels
                .iter()
                .any(|label| label == GRAPH_REPAIR_LABEL || label == VIZIER_LABEL);
    }
    Ok(if emergency {
        Ok(())
    } else {
        Err(format!(
            "{actor} holds an ordinary ticket; only the operator, an incident commander, a \
             justiciar, a graph-repair worker or a vizier round launches a ticket in the cloud"
        ))
    })
}

/// Why dispatch could not send `ticket` to the cloud now, or `None` when it could.
fn refusal(
    conn: &Connection,
    ticket: &TicketId,
    routing: &Routing,
    cloud: &CloudPool,
    provider: CloudProvider,
    now: Timestamp,
) -> Result<Option<String>> {
    let Some(row) = tickets::load(conn, ticket.as_str())? else {
        return Ok(Some(format!("{ticket} is no ticket")));
    };
    if let Some(assignee) = &row.assignee {
        return Ok(Some(format!("{ticket} is claimed by {assignee}")));
    }
    if row.status != Status::Open {
        let status = serde_json::to_value(row.status)
            .ok()
            .and_then(|status| status.as_str().map(|s| s.replace('_', " ")))
            .unwrap_or_default();
        return Ok(Some(format!("{ticket} is {status}, not open")));
    }
    if let Some((machine, _, _)) = fleet::reservation_of(conn, ticket.as_str())? {
        return Ok(Some(format!("{ticket} is already reserved for {machine}")));
    }
    let Some(ready) = super::queue::ready_one(conn, ticket, CLOUD_MACHINE, now)? else {
        return Ok(Some(format!(
            "{ticket} is not ready: it waits on another ticket, is set aside, or is an epic"
        )));
    };
    let platforms = super::families::platforms(conn)?;
    let families = cloud.families(platforms.iter().map(|(name, p)| (name.as_str(), p)));
    Ok(ready_refusal(&ready, routing, cloud, &families, provider))
}

/// Why a ready ticket cannot run in the cloud on `provider`, or `None` when it can. Shared
/// between manual cloud launches and automatic Codex Cloud dispatch.
pub(super) fn ready_refusal(
    ready: &ReadyTicket,
    routing: &Routing,
    cloud: &CloudPool,
    families: &[String],
    provider: CloudProvider,
) -> Option<String> {
    let ticket = &ready.id;
    if let Some(pin) = &ready.pins.machine
        && !ready.pins.admits_machine(CLOUD_MACHINE)
    {
        return Some(format!("{ticket} is pinned to machine {pin}"));
    }
    if let Some(pin) = &ready.pins.provider
        && !ready.pins.admits_provider(provider.as_str())
    {
        return Some(format!("{ticket} is pinned to provider {pin}"));
    }
    if let Some(os) = ready.needs_os
        && os != Os::Linux
    {
        return Some(format!("{ticket} needs {}", os.as_str()));
    }
    if let Some(capability) = ready.unmet_need(routing.offers(CLOUD_MACHINE).as_deref()) {
        return Some(format!(
            "{ticket} needs {capability}, which [pool.cloud] does not offer"
        ));
    }
    // Share the cloud eligibility rule with automatic dispatch (`cloud_fit_refusal`): ordinary
    // tickets defer unavailable families, regressions and explicit check repairs must run their
    // repaired families on Linux, and every ticket is refused on `refuse_paths`.
    if let Some(refusal) =
        ignite_core::dispatch::cloud_fit_refusal(ready, Os::Linux, families, &cloud.refuse_paths)
    {
        return Some(match refusal {
            CloudFitRefusal::NeedsOs(os) => format!("{ticket} needs {}", os.as_str()),
            CloudFitRefusal::RefusedPath(file) => format!(
                "{ticket} names {file}, which matches [pool.cloud] refuse_paths: the cloud skips \
                 the families that check it"
            ),
            CloudFitRefusal::RefusedSavedPath(file) => format!(
                "{ticket}'s saved branch changes {file}, which matches [pool.cloud] \
                 refuse_paths: the cloud skips the families that check it"
            ),
            CloudFitRefusal::UnfitFamilies(unfit) => {
                let kind = if ready.kind == TicketKind::Regression {
                    "is a regression in"
                } else {
                    "repairs"
                };
                format!(
                    "{ticket} {kind} check families the cloud cannot run on Linux: {}",
                    unfit.join(", ")
                )
            }
        });
    }
    None
}
