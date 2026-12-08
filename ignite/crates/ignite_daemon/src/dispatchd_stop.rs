//! `ignite pool stop <ticket | session>`: ending one pool worker without its help (see
//! `ignite_core::protocol::hub::stop`).
//!
//! The daemon the command reaches finds the worker. When this machine holds the worker's tree,
//! it returns the ticket as a shed does, ending the CLI turn or stopping only the selected
//! desktop ticket's commands. The tree's work is saved unless discarded, and the ticket is
//! released with [`ReleaseCause::Stopped`], which the hub does not count against the ticket.
//! Otherwise the hub sends the order to the machine holding the claim on its next heartbeat.
//! If that machine has no matching lease, it asks the hub to release the claim.

use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::hub::shed::ShedDone;
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::hub::{HeartbeatReply, Release, ReleaseCause};
use ignite_core::protocol::tickets::{
    BatchRequest, Operation, Status, Ticket, TicketFields, TicketQuery,
};
use ignite_core::traits::{Error, Result};

use super::HeadlessDispatch;
use super::shed::TakeBack;
use crate::server::Context;

/// The worker a target names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopTarget {
    pub ticket: TicketId,
    pub session: SessionId,
    /// The machine to send the order to through the hub, or `None` for a local lease.
    pub via_hub: Option<MachineId>,
}

impl HeadlessDispatch {
    /// Carries out the stops a heartbeat's reply carries.
    pub fn heard_stops(&self, ctx: &Context, reply: &HeartbeatReply) {
        for order in &reply.stops {
            match self.stop_worker(ctx, order) {
                Ok(lines) => {
                    for line in lines {
                        eprintln!("ignite: {line}");
                    }
                }
                Err(error) => eprintln!(
                    "ignite: {} on {} was not stopped: {error}",
                    order.session, order.ticket
                ),
            }
        }
    }

    /// Finds the worker that `target` names: a session, or the ticket a session holds. A worker
    /// on this machine is found without the hub.
    pub fn stop_target(&self, ctx: &Context, target: &str) -> Result<StopTarget> {
        let holders = self.host.ticket_holders();
        let by_ticket = holders.iter().find(|(_, ticket)| ticket.as_str() == target);
        let mut by_session = holders
            .iter()
            .filter(|(session, _)| session.as_str() == target);
        let here = by_ticket.or_else(|| by_session.next());
        if let Some((session, ticket)) = here {
            if by_ticket.is_none() && by_session.next().is_some() {
                return Err(ambiguous_session(target));
            }
            return Ok(StopTarget {
                ticket: ticket.clone(),
                session: session.clone(),
                via_hub: None,
            });
        }
        let ticket = held_at_hub(ctx, target)?;
        let (Some(session), Some(machine)) = (ticket.session.clone(), ticket.machine.clone())
        else {
            return Err(Error::NotFound(format!(
                "{} is in progress but the hub names no session and machine for it",
                ticket.id
            )));
        };
        Ok(StopTarget {
            ticket: ticket.id,
            session,
            via_hub: Some(machine),
        })
    }

    /// Ends the worker that `order` names or releases its hub claim if there is no matching tree.
    /// A worker that is landing, releasing or closing its ticket is left to finish.
    pub fn stop_worker(&self, ctx: &Context, order: &StopOrder) -> Result<Vec<String>> {
        let (ticket, session) = (&order.ticket, &order.session);
        if let Some(claim) = &order.claim {
            if !self.host.has_ticket_lease(session, ticket)? {
                if self.host.ending_lease(session, ticket) {
                    return Err(Error::Conflict(format!(
                        "{session} is already finishing {ticket}"
                    )));
                }
                ctx.hub.recover_release(&Release {
                    ticket: ticket.clone(),
                    machine: ctx.machine.clone(),
                    session: session.clone(),
                    reason: order.orphan_comment(),
                    needs: None,
                    branch: None,
                    files: Vec::new(),
                    saved_commits: None,
                    cause: ReleaseCause::Stopped,
                    recovery: Some(claim.clone()),
                    hold: None,
                })?;
                let mut lines = vec![format!(
                    "stopped  {session} on {ticket}: no matching tree lease, the claim was \
                     released and any existing saved branch was kept"
                )];
                record_stop(ctx, order, "no matching tree lease", &mut lines);
                return Ok(lines);
            }
            if !claim.matches_claim(&ctx.hub.ticket(ticket)?.ticket, &ctx.machine, session) {
                return Err(Error::Conflict(format!(
                    "the claim for {ticket} changed before the stop"
                )));
            }
        }
        let reason = order.comment();
        let back = TakeBack {
            told: format!("refused  you were stopped: {reason}"),
            reason: &reason,
            cause: ReleaseCause::Stopped,
            discard: order.discard,
        };
        let mut notes = Vec::new();
        self.take_back(session, ticket, &back, &mut notes)?;
        self.forget_taken(&[(ticket.clone(), session.clone())]);
        let work = if order.discard {
            "its work was discarded"
        } else {
            "its work is saved"
        };
        let stopped = if session.is_cli() {
            "its turn ended"
        } else {
            "its ticket commands ended"
        };
        record_stop(ctx, order, work, &mut notes);
        let mut lines = vec![format!(
            "stopped  {session} on {ticket}: {stopped}, {work} and the ticket is open"
        )];
        lines.extend(notes);
        Ok(lines)
    }

    /// Sets the ticket's allocation to zero, so that the pool does not hand it straight back
    /// out (`ignite pool stop --park`).
    pub fn park(ctx: &Context, ticket: &TicketId) -> Result<()> {
        let request = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Update {
                id: ticket.to_string(),
                set: Some(TicketFields {
                    allocation: Some(Some(0)),
                    ..TicketFields::default()
                }),
                add_labels: Vec::new(),
                remove_labels: Vec::new(),
                set_meta: std::collections::BTreeMap::new(),
                unset_meta: Vec::new(),
            }],
        };
        ctx.hub.batch(&request).map(|_| ())
    }
}

fn record_stop(ctx: &Context, order: &StopOrder, result: &str, notes: &mut Vec<String>) {
    let done = ShedDone {
        machine: ctx.machine.clone(),
        summary: format!(
            "stopped {} on {}, {result}; by {}: {}",
            order.session,
            order.ticket,
            order.by,
            order.reason.trim()
        ),
    };
    if let Err(error) = ctx.hub.shed_done(&done) {
        notes.push(format!(
            "warning  the stop was not recorded in the fleet's changes: {error}"
        ));
    }
}

/// The in-progress ticket that `target` names at the hub, as a ticket ID or as the session that
/// holds it.
fn held_at_hub(ctx: &Context, target: &str) -> Result<Ticket> {
    if let Ok(id) = TicketId::new(target) {
        match ctx.hub.ticket(&id) {
            Ok(detail) if detail.ticket.status == Status::InProgress => return Ok(detail.ticket),
            Ok(detail) => {
                return Err(Error::Conflict(format!(
                    "{id} is {}, so no worker holds it",
                    format!("{:?}", detail.ticket.status).to_lowercase()
                )));
            }
            Err(Error::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    let query = TicketQuery {
        status: Some(Status::InProgress),
        assignee: Some(target.to_owned()),
        ..TicketQuery::default()
    };
    let mut held = ctx.hub.tickets(&query)?.into_iter().filter(|ticket| {
        ticket
            .session
            .as_ref()
            .is_some_and(|s| s.as_str() == target)
    });
    let ticket = held.next().ok_or_else(|| {
        Error::NotFound(format!(
            "no worker holds a ticket or session named {target}; `ignite pool list` shows \
                 this machine's workers"
        ))
    })?;
    if held.next().is_some() {
        return Err(ambiguous_session(target));
    }
    Ok(ticket)
}

fn ambiguous_session(target: &str) -> Error {
    Error::Conflict(format!(
        "{target} holds multiple tickets. Pass the ticket ID to stop."
    ))
}
