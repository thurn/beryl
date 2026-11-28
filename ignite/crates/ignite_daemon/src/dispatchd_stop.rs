//! `ignite pool stop <ticket | session>`: ending one pool worker without its help (see
//! `ignite_core::protocol::hub::stop`).
//!
//! The daemon the command reaches finds the worker. When this machine holds the worker's tree,
//! it ends the worker at once, as a shed does: the turn ends and the slot is freed, the verbs
//! it started stop, an `ignite wait` it is blocked in ends, the tree's work is saved (unless
//! discarded) and the ticket is released with [`ReleaseCause::Stopped`], which the hub does not
//! count against the ticket. Otherwise it gives the order to the hub, and the machine that holds
//! the ticket carries it out when its next heartbeat's reply carries it.

use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::hub::shed::ShedDone;
use ignite_core::protocol::hub::stop::StopOrder;
use ignite_core::protocol::hub::{HeartbeatReply, ReleaseCause};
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
    /// The machine that holds the ticket, or `None` when it is this one.
    pub elsewhere: Option<MachineId>,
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
        let here = self
            .host
            .holders()
            .into_iter()
            .find(|(session, ticket)| session.as_str() == target || ticket.as_str() == target);
        if let Some((session, ticket)) = here {
            return Ok(StopTarget {
                ticket,
                session,
                elsewhere: None,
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
        if machine == ctx.machine {
            return Err(Error::NotFound(format!(
                "the hub says {session} works {} on this machine, but this machine holds no \
                 tree for it",
                ticket.id
            )));
        }
        Ok(StopTarget {
            ticket: ticket.id,
            session,
            elsewhere: Some(machine),
        })
    }

    /// Ends the worker that `order` names, which must hold its ticket's tree on this machine,
    /// and returns the reply lines. A worker that is landing, releasing or closing its ticket is
    /// left alone, because its ticket is about to end anyway.
    pub fn stop_worker(&self, ctx: &Context, order: &StopOrder) -> Result<Vec<String>> {
        let (ticket, session) = (&order.ticket, &order.session);
        if self.host.holders().get(session) != Some(ticket) {
            return Err(Error::NotFound(format!(
                "{session} holds no tree for {ticket} on this machine"
            )));
        }
        if self.host.ending_ticket(session) {
            return Err(Error::Conflict(format!(
                "{session} is landing, releasing or closing {ticket} now, so it was left to \
                 finish"
            )));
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
        let done = ShedDone {
            machine: ctx.machine.clone(),
            summary: format!(
                "stopped {session} on {ticket}, {work}; by {}: {}",
                order.by,
                order.reason.trim()
            ),
        };
        if let Err(error) = ctx.hub.shed_done(&done) {
            notes.push(format!(
                "warning  the stop was not recorded in the fleet's changes: {error}"
            ));
        }
        let mut lines = vec![format!(
            "stopped  {session}: its turn ended, {work} and {ticket} is open"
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
    ctx.hub
        .tickets(&query)?
        .into_iter()
        .find(|ticket| {
            ticket
                .session
                .as_ref()
                .is_some_and(|s| s.as_str() == target)
        })
        .ok_or_else(|| {
            Error::NotFound(format!(
                "no worker holds a ticket or session named {target}; `ignite pool list` shows \
                 this machine's workers"
            ))
        })
}
