//! `ignite tell` on a fleet machine: [`ignite_core::protocol::tell`] says what a tell is and
//! writes it through the machine's hub client.
//!
//! The holder's daemon may be on another machine, so the daemon that answers `--now` cannot see
//! what it did. The holder's daemon records that in the ticket's metadata key `tell_now_did`
//! (see [`acknowledge`]), and `ignite tell --now` waits on the hub's feed for the record and
//! reports it. Without one it says that it does not know whether the turn ended.

use std::collections::BTreeMap;

use ignite_core::ids::{Seq, TicketId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::tell::{self as shared, TellStore, Told};
use ignite_core::protocol::tickets::{
    BatchRequest, Operation, Status, Ticket, TicketDetail, TicketQuery,
};
use ignite_core::traits::{Hub, Result};

use super::hub_exit;
use crate::clid::messages::Delivery;
use crate::server::{Context, Verb};

/// How many times `ignite tell --now` waits on the hub's feed for the holder's daemon to record
/// what it did, and how long each wait is. That daemon reads the feed every 10 seconds, in its
/// dispatch loop, so 45 seconds leaves room for a slow round.
const ACK_ROUNDS: u32 = 9;
const ACK_WAIT_S: u32 = 5;

/// `ignite tell [--now] <ticket | session> "<text>"` and `ignite tell --all "<text>"`.
pub struct TellVerb;

impl Verb for TellVerb {
    fn name(&self) -> &'static str {
        "tell"
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let told = shared::parse(&req.args).and_then(|tell| {
            let sender = req
                .session
                .as_ref()
                .map(ignite_core::ids::SessionId::as_str);
            shared::tell(&mut HubStore(ctx.hub.as_ref()), sender, tell)
        });
        match told {
            Ok(Told::Refused(text)) => Reply::text(Exit::Usage, text),
            Ok(Told::Done(text)) => Reply::text(Exit::Success, text),
            Ok(Told::Urgent {
                ticket,
                session,
                tell,
            }) => {
                let text = match await_ack(ctx, &ticket, tell) {
                    Some(did) => {
                        format!("told     {ticket} and its session {session}, whose daemon {did}")
                    }
                    None => format!(
                        "told     {ticket} and its session {session}; its daemon has not said \
                         within {} s whether it ended the running turn, so the message may wait \
                         for the turn to end",
                        ACK_ROUNDS * ACK_WAIT_S
                    ),
                };
                Reply::text(Exit::Success, text)
            }
            Err(error) => Reply::text(hub_exit(&error), error.to_string()),
        }
    }
}

/// The tickets a tell reads and writes, through the machine's hub client.
pub(super) struct HubStore<'a>(pub(super) &'a dyn Hub);

impl TellStore for HubStore<'_> {
    fn ticket(&mut self, id: &TicketId) -> Result<TicketDetail> {
        self.0.ticket(id)
    }

    fn in_progress(&mut self) -> Result<Vec<Ticket>> {
        self.0.tickets(&TicketQuery {
            status: Some(Status::InProgress),
            ..TicketQuery::default()
        })
    }

    fn batch(&mut self, request: &BatchRequest) -> Result<()> {
        self.0.batch(request).map(|_| ())
    }
}

/// The metadata key that holds the number of the latest urgent tell's comment.
pub(crate) const NOW_KEY: &str = ignite_core::protocol::cli::TELL_NOW_KEY;

/// The metadata key in which the holder's daemon records what delivering an urgent tell did:
/// `{"tell": <comment number>, "did": "<what it did>"}`.
const DID_KEY: &str = "tell_now_did";

/// Records on `ticket` what delivering urgent tell number `tell` did, for the `ignite tell
/// --now` that waits for it. A failure to record is only logged: the message was queued or not
/// either way, and the sender then says that it does not know.
pub(super) fn acknowledge(
    ctx: &Context,
    ticket: &TicketId,
    tell: u64,
    delivered: &Result<Delivery>,
) {
    let did = match delivered {
        Ok(delivery) => delivery.describe().to_owned(),
        Err(error) => format!("could not queue the message: {error}"),
    };
    let request = BatchRequest {
        ops: vec![Operation::Update {
            id: ticket.to_string(),
            set: None,
            add_labels: Vec::new(),
            remove_labels: Vec::new(),
            set_meta: BTreeMap::from([(
                DID_KEY.to_owned(),
                serde_json::json!({ "tell": tell, "did": did }),
            )]),
            unset_meta: Vec::new(),
        }],
        ..BatchRequest::default()
    };
    if let Err(error) = ctx.hub.batch(&request) {
        eprintln!("ignite: could not record on {ticket} what its urgent tell did: {error}");
    }
}

/// What the holder's daemon recorded for urgent tell number `tell` on `ticket`, if it has.
pub(super) fn acknowledged(ctx: &Context, ticket: &TicketId, tell: u64) -> Option<String> {
    let detail = ctx.hub.ticket(ticket).ok()?;
    let did = detail.ticket.metadata.get(DID_KEY)?;
    if did.get("tell")?.as_u64()? != tell {
        return None;
    }
    did.get("did")?.as_str().map(str::to_owned)
}

/// Waits on the hub's feed for the holder's daemon to record what urgent tell number `tell` on
/// `ticket` did, for at most [`ACK_ROUNDS`] waits of [`ACK_WAIT_S`] seconds each.
fn await_ack(ctx: &Context, ticket: &TicketId, tell: u64) -> Option<String> {
    let mut since = ctx.hub.feed(Seq(u64::MAX), 0).ok().map(|batch| batch.seq);
    for _ in 0..ACK_ROUNDS {
        if let Some(did) = acknowledged(ctx, ticket, tell) {
            return Some(did);
        }
        let position = since?;
        since = ctx
            .hub
            .feed(position, ACK_WAIT_S)
            .ok()
            .map(|batch| batch.seq);
    }
    acknowledged(ctx, ticket, tell)
}
