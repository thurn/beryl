//! `ignite tell`: a correction to work in flight. The text becomes a comment on the ticket, and
//! the ticket's metadata key `tell` is set to that comment's number in the same batch. The
//! daemon sees the new number in the feed and sends the text when a CLI worker holds the ticket.
//! Anyone working from a desktop session can read the comment on the ticket.
//!
//! An ordinary tell reaches the session when its turn ends. For a CLI worker (a session the
//! daemon runs as headless CLI turns, `cli-<app>-<id>`) a tell can also be urgent: `--now`, and
//! every tell from the holder of an in-progress incident or justiciar ticket, sets the metadata key
//! `tell_now` to the same comment number, and the holder's daemon then ends the running turn and
//! starts the next one with the text. A desktop session's turn cannot be ended from outside, so
//! `--now` to one is refused.
//!
//! The holder's daemon may be on another machine, so the daemon that answers `--now` cannot see
//! what it did. The holder's daemon records that in the ticket's metadata key `tell_now_did`
//! (see [`acknowledge`]), and `ignite tell --now` waits on the hub's feed for the record and
//! reports it. Without one it says that it does not know whether the turn ended.

use std::collections::BTreeMap;

use ignite_core::ids::{Seq, SessionId, TicketId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::emergency::has_emergency_label;
use ignite_core::protocol::tickets::{
    BatchRequest, Operation, Precondition, Status, Ticket, TicketQuery,
};
use ignite_core::traits::{Error, Result};

use super::cli::is_cli_session;
use super::hub_exit;
use crate::clid::messages::Delivery;
use crate::server::{Context, Verb};

/// Attempts at a batch whose tickets changed between reading and writing.
const ATTEMPTS: u32 = 3;

/// How many times `ignite tell --now` waits on the hub's feed for the holder's daemon to record
/// what it did, and how long each wait is. That daemon reads the feed every 10 seconds, in its
/// dispatch loop, so 45 seconds leaves room for a slow round.
const ACK_ROUNDS: u32 = 9;
const ACK_WAIT_S: u32 = 5;

/// The usage line of `ignite tell`.
const USAGE: &str = "usage: ignite tell [--now] <ticket | session> \"<text>\" | \
                     ignite tell --all \"<text>\"";

/// `ignite tell [--now] <ticket | session> "<text>"` and `ignite tell --all "<text>"`.
pub struct TellVerb;

impl Verb for TellVerb {
    fn name(&self) -> &'static str {
        "tell"
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let flag = |name: &str| req.args.iter().any(|a| a == name);
        let (all, now) = (flag("--all"), flag("--now"));
        let words: Vec<&str> = req
            .args
            .iter()
            .map(String::as_str)
            .filter(|a| *a != "--all" && *a != "--now")
            .collect();
        let result = match (all, now, words.as_slice()) {
            (true, true, _) => Ok(Reply::text(
                Exit::Usage,
                "refused  `--now` works only for one ticket or session held by a CLI worker",
            )),
            (true, false, [text]) => tell_all(ctx, req, &signed(req, text)),
            (false, _, [target, text]) => tell_one(ctx, req, target, &signed(req, text), now),
            _ => Err(Error::Invalid(USAGE.to_owned())),
        };
        result.unwrap_or_else(|error| Reply::text(hub_exit(&error), error.to_string()))
    }
}

/// The text with the sending session in front, so a comment's author is a session a reader can
/// look up and not only the machine that wrote it. A caller with no session sends the text as
/// it is.
fn signed(req: &Request, text: &str) -> String {
    match &req.session {
        Some(session) => format!("from {session}: {text}"),
        None => text.to_owned(),
    }
}

/// Whether someone is working the ticket now, so the text should be sent as well as recorded.
fn held(ticket: &Ticket) -> bool {
    ticket.status == Status::InProgress && ticket.session.is_some()
}

/// Whether the daemon can send the comment to the ticket holder's next turn.
fn deliverable(ticket: &Ticket) -> bool {
    held(ticket) && ticket.session.as_ref().is_some_and(is_cli_session)
}

/// Whether the tell is urgent for `ticket`'s holder: it is held by a CLI worker, and the sender
/// asked for `--now` or holds an incident or justiciar ticket.
fn urgent(ticket: &Ticket, now: bool, emergency_sender: bool) -> bool {
    deliverable(ticket) && (now || emergency_sender)
}

/// Whether the sender holds an incident or justiciar ticket among the in-progress tickets.
fn from_emergency_holder(req: &Request, tickets: &[Ticket]) -> bool {
    req.session.as_ref().is_some_and(|sender| {
        tickets
            .iter()
            .any(|t| t.session.as_ref() == Some(sender) && has_emergency_label(&t.labels))
    })
}

fn in_progress(ctx: &Context) -> Result<Vec<Ticket>> {
    ctx.hub.tickets(&TicketQuery {
        status: Some(Status::InProgress),
        ..TicketQuery::default()
    })
}

fn tell_one(ctx: &Context, req: &Request, target: &str, text: &str, now: bool) -> Result<Reply> {
    let tickets = in_progress(ctx)?;
    let ticket = if let Ok(id) = TicketId::new(target) {
        ctx.hub.ticket(&id)?.ticket
    } else {
        let session = SessionId::new(target)
            .map_err(|_| Error::Invalid(format!("{target} is neither a ticket nor a session")))?;
        tickets
            .iter()
            .find(|t| t.session.as_ref() == Some(&session))
            .cloned()
            .ok_or_else(|| Error::Invalid(format!("{session} holds no ticket")))?
    };
    let mark = deliverable(&ticket);
    if let (true, true, Some(session)) = (now, held(&ticket), &ticket.session)
        && !is_cli_session(session)
    {
        return Ok(Reply::text(
            Exit::Usage,
            format!(
                "refused  `--now` works only for CLI workers, and {session} is a desktop session"
            ),
        ));
    }
    let urgent = urgent(&ticket, now, from_emergency_holder(req, &tickets));
    let numbers = write(ctx, &[(ticket.id.clone(), mark, urgent)], text)?;
    let text = match (&ticket.session, mark) {
        (Some(session), true) if urgent => {
            let tell = numbers.first().copied().unwrap_or_default();
            match await_ack(ctx, &ticket.id, tell) {
                Some(did) => format!(
                    "told     {} and its session {session}, whose daemon {did}",
                    ticket.id
                ),
                None => format!(
                    "told     {} and its session {session}; its daemon has not said within {} s \
                     whether it ended the running turn, so the message may wait for the turn \
                     to end",
                    ticket.id,
                    ACK_ROUNDS * ACK_WAIT_S
                ),
            }
        }
        (Some(session), true) => format!("told     {} and its session {session}", ticket.id),
        (Some(session), false) if held(&ticket) => {
            format!("commented {} for desktop session {session}", ticket.id)
        }
        _ => format!(
            "commented {}; nobody holds it, so whoever starts it reads it in the brief",
            ticket.id
        ),
    };
    Ok(Reply::text(Exit::Success, text))
}

fn tell_all(ctx: &Context, req: &Request, text: &str) -> Result<Reply> {
    let in_progress = in_progress(ctx)?;
    let emergency_sender = from_emergency_holder(req, &in_progress);
    let tickets: Vec<(TicketId, bool, bool)> = in_progress
        .iter()
        .map(|t| {
            (
                t.id.clone(),
                deliverable(t),
                urgent(t, false, emergency_sender),
            )
        })
        .collect();
    if tickets.is_empty() {
        return Ok(Reply::text(Exit::Success, "no ticket is in progress"));
    }
    write(ctx, &tickets, text)?;
    let names: Vec<&str> = tickets.iter().map(|(id, _, _)| id.as_str()).collect();
    let action = if tickets.iter().all(|(_, delivered, _)| *delivered) {
        "told"
    } else {
        "commented"
    };
    Ok(Reply::text(
        Exit::Success,
        format!("{action} {}", names.join(", ")),
    ))
}

/// Comments on every ticket, and marks each one `mark`ed for delivery, and each one marked
/// urgent as urgent too, in one batch. The comment's number is the next after the ticket's last,
/// which the batch's version preconditions keep true; a ticket that changed meanwhile is read
/// again. Returns each ticket's new comment number, in order.
fn write(ctx: &Context, tickets: &[(TicketId, bool, bool)], text: &str) -> Result<Vec<u64>> {
    let mut last = Error::Conflict("not attempted".to_owned());
    for _ in 0..ATTEMPTS {
        let mut request = BatchRequest::default();
        let mut numbers = Vec::new();
        for (id, mark, urgent) in tickets {
            let detail = ctx.hub.ticket(id)?;
            request.preconditions.push(Precondition::Version {
                id: id.clone(),
                version: detail.ticket.version,
            });
            request.ops.push(Operation::Comment {
                id: id.to_string(),
                text: text.to_owned(),
            });
            let n = detail
                .comments
                .iter()
                .flatten()
                .map(|c| c.n)
                .max()
                .unwrap_or(0)
                + 1;
            numbers.push(u64::from(n));
            if *mark {
                request.ops.push(Operation::Update {
                    id: id.to_string(),
                    set: None,
                    add_labels: Vec::new(),
                    remove_labels: Vec::new(),
                    set_meta: tell_meta(n, *urgent),
                    unset_meta: Vec::new(),
                });
            }
        }
        match ctx.hub.batch(&request) {
            Ok(_) => return Ok(numbers),
            Err(error @ Error::Conflict(_)) => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

/// The metadata that marks comment `n` for delivery: `tell`, and for an urgent tell also
/// `tell_now` (see `deliver_tell`).
fn tell_meta(n: u32, urgent: bool) -> BTreeMap<String, serde_json::Value> {
    let mut meta = BTreeMap::from([("tell".to_owned(), serde_json::Value::from(n))]);
    if urgent {
        meta.insert(NOW_KEY.to_owned(), serde_json::Value::from(n));
    }
    meta
}

/// The metadata key that holds the number of the latest urgent tell's comment.
pub(crate) const NOW_KEY: &str = "tell_now";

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
