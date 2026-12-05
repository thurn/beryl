//! `ignite tell`: a correction to work in flight. The text becomes a comment on the ticket, and
//! the ticket's metadata key `tell` is set to that comment's number in the same batch. The
//! daemon holding the ticket sees the new number in the feed and sends the text when a CLI
//! worker holds it. Anyone working from a desktop session can read the comment on the ticket.
//!
//! An ordinary tell reaches the session when its turn ends. For a CLI worker (a session the
//! daemon runs as headless CLI turns, `cli-<app>-<id>`) a tell can also be urgent: `--now`, and
//! every tell from the holder of an in-progress incident or justiciar ticket, sets the metadata
//! key [`TELL_NOW_KEY`] to the same comment number, and the holder's daemon then ends the
//! running turn and starts the next one with the text. A desktop session's turn cannot be ended
//! from outside, so `--now` to one is refused.
//!
//! [`tell`] is the one implementation. A fleet machine's daemon runs it over its hub client, and
//! the hub runs it for a cloud session's `POST /cloud/v1/tells` ([`CloudTell`]) over its
//! database, so a tell from either reaches the holder the same way.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{SessionId, TicketId};
use crate::protocol::cli::TELL_NOW_KEY;
use crate::protocol::emergency::has_emergency_label;
use crate::protocol::tickets::{
    BatchRequest, Operation, Precondition, Status, Ticket, TicketDetail,
};
use crate::traits::{Error, Result};

/// The ticket metadata key set to the number of the latest comment to deliver to the holder.
pub const TELL_KEY: &str = "tell";

/// The start of every CLI session and slot placeholder.
pub const CLI_PREFIX: &str = "cli-";

/// What follows the app in a slot's placeholder, `cli-<app>-slot-<k>`.
const SLOT_INFIX: &str = "-slot-";

/// Attempts at a batch whose tickets changed between reading and writing.
const ATTEMPTS: u32 = 3;

/// The usage line of `ignite tell`.
pub const USAGE: &str = "usage: ignite tell [--now] <ticket | session> \"<text>\" | \
                         ignite tell --all \"<text>\"";

/// The text a session receives for the told comment number `n`, `text`, on `ticket`; `urgent`
/// for one sent with `--now`. An urgent tell is an order that ends the running turn, and it says
/// so, so the worker does it before whatever its transcript says it was in the middle of.
///
/// Every tell asks the worker to reply on the ticket. The person who sent it otherwise cannot
/// tell whether the worker saw it, or what it will do about it, until something lands.
pub fn told_text(ticket: &TicketId, n: u64, text: &str, urgent: bool) -> String {
    let head = if urgent {
        format!(
            "Urgent order about {ticket}, sent with `ignite tell --now`. Do this before anything \
             else: {text}"
        )
    } else {
        format!("Message about {ticket}: {text}")
    };
    format!(
        "{head}\n\nReply now with `ignite ticket comment {ticket} \"<reply>\"`: say that you saw \
         comment {n} and what you will do next."
    )
}

/// The app and slot number of a CLI slot's placeholder, `cli-<app>-slot-<k>`.
pub fn cli_slot_of(session: &SessionId) -> Option<(&str, u32)> {
    let (app, index) = session
        .as_str()
        .strip_prefix(CLI_PREFIX)?
        .rsplit_once(SLOT_INFIX)?;
    Some((app, index.parse().ok()?))
}

/// Whether `session` is a session a daemon runs as CLI turns, `cli-<app>-<id>`, rather than a
/// desktop session, a cloud session or a slot's placeholder.
pub fn is_cli_session(session: &SessionId) -> bool {
    session.as_str().starts_with(CLI_PREFIX) && cli_slot_of(session).is_none()
}

/// `POST /cloud/v1/tells`: an `ignite tell` from a cloud session. The sender is the token's
/// session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudTell {
    /// The arguments of `ignite tell`, flags included, as a fleet machine's daemon gets them.
    pub args: Vec<String>,
}

/// The reply to `POST /cloud/v1/tells`: what `ignite tell` prints, and whether the tell was
/// refused (exit 1) rather than made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudTold {
    pub refused: bool,
    pub text: String,
}

/// Whom a tell goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    /// Every in-progress ticket.
    All,
    /// A ticket, or the session holding one.
    One(&'a str),
}

/// One `ignite tell`, its arguments parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tell<'a> {
    pub target: Target<'a>,
    pub text: &'a str,
    /// `--now`.
    pub now: bool,
}

/// What a tell did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// Nothing was written; the text says why.
    Refused(String),
    /// Written; the text says to whom.
    Done(String),
    /// Written as urgent comment number `tell` on `ticket`, held by the CLI worker `session`,
    /// whose daemon records what it did in the metadata key `tell_now_did`.
    Urgent {
        ticket: TicketId,
        session: SessionId,
        tell: u64,
    },
}

/// The tickets a tell reads and writes: a hub client on a fleet machine, the hub's database for
/// a cloud session.
pub trait TellStore {
    fn ticket(&mut self, id: &TicketId) -> Result<TicketDetail>;
    fn in_progress(&mut self) -> Result<Vec<Ticket>>;
    /// Applies every operation or none; a failed precondition is [`Error::Conflict`].
    fn batch(&mut self, request: &BatchRequest) -> Result<()>;
}

/// The tell that `ignite tell`'s arguments ask for, or the usage error.
pub fn parse(args: &[String]) -> Result<Tell<'_>> {
    let flag = |name: &str| args.iter().any(|a| a == name);
    let (all, now) = (flag("--all"), flag("--now"));
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--all" && *a != "--now")
        .collect();
    match (all, words.as_slice()) {
        (true, [text]) => Ok(Tell {
            target: Target::All,
            text,
            now,
        }),
        (false, [target, text]) => Ok(Tell {
            target: Target::One(target),
            text,
            now,
        }),
        _ => Err(Error::Invalid(USAGE.to_owned())),
    }
}

/// Makes `tell` from `sender`, the sending session if it has one.
pub fn tell(store: &mut dyn TellStore, sender: Option<&str>, tell: Tell<'_>) -> Result<Told> {
    let text = signed(sender, tell.text);
    match tell.target {
        Target::All if tell.now => Ok(Told::Refused(
            "refused  `--now` works only for one ticket or session held by a CLI worker".to_owned(),
        )),
        Target::All => tell_all(store, sender, &text),
        Target::One(target) => tell_one(store, sender, target, &text, tell.now),
    }
}

/// The text with the sending session in front, so a comment's author is a session a reader can
/// look up and not only the machine that wrote it. A caller with no session sends the text as
/// it is.
fn signed(sender: Option<&str>, text: &str) -> String {
    match sender {
        Some(session) => format!("from {session}: {text}"),
        None => text.to_owned(),
    }
}

/// Whether someone is working the ticket now, so the text should be sent as well as recorded.
fn held(ticket: &Ticket) -> bool {
    ticket.status == Status::InProgress && ticket.session.is_some()
}

/// Whether a daemon can send the comment to the ticket holder's next turn.
fn deliverable(ticket: &Ticket) -> bool {
    held(ticket) && ticket.session.as_ref().is_some_and(is_cli_session)
}

/// Whether the tell is urgent for `ticket`'s holder: it is held by a CLI worker, and the sender
/// asked for `--now` or holds an incident or justiciar ticket.
fn urgent(ticket: &Ticket, now: bool, emergency_sender: bool) -> bool {
    deliverable(ticket) && (now || emergency_sender)
}

/// Whether the sender holds an incident or justiciar ticket among the in-progress tickets.
fn from_emergency_holder(sender: Option<&str>, tickets: &[Ticket]) -> bool {
    sender.is_some_and(|sender| {
        tickets.iter().any(|t| {
            t.session.as_ref().is_some_and(|s| s.as_str() == sender)
                && has_emergency_label(&t.labels)
        })
    })
}

fn tell_one(
    store: &mut dyn TellStore,
    sender: Option<&str>,
    target: &str,
    text: &str,
    now: bool,
) -> Result<Told> {
    let tickets = store.in_progress()?;
    let ticket = if let Ok(id) = TicketId::new(target) {
        store.ticket(&id)?.ticket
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
        return Ok(Told::Refused(format!(
            "refused  `--now` works only for CLI workers, and {session} is a desktop session"
        )));
    }
    let urgent = urgent(&ticket, now, from_emergency_holder(sender, &tickets));
    let numbers = write(store, &[(ticket.id.clone(), mark, urgent)], text)?;
    Ok(match (ticket.session, mark) {
        (Some(session), true) if urgent => Told::Urgent {
            ticket: ticket.id,
            session,
            tell: numbers.first().copied().unwrap_or_default(),
        },
        (Some(session), true) => {
            Told::Done(format!("told     {} and its session {session}", ticket.id))
        }
        (Some(session), false) if ticket.status == Status::InProgress => Told::Done(format!(
            "commented {} for desktop session {session}",
            ticket.id
        )),
        _ => Told::Done(format!(
            "commented {}; nobody holds it, so whoever starts it reads it in the brief",
            ticket.id
        )),
    })
}

fn tell_all(store: &mut dyn TellStore, sender: Option<&str>, text: &str) -> Result<Told> {
    let in_progress = store.in_progress()?;
    let emergency_sender = from_emergency_holder(sender, &in_progress);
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
        return Ok(Told::Done("no ticket is in progress".to_owned()));
    }
    write(store, &tickets, text)?;
    let names: Vec<&str> = tickets.iter().map(|(id, _, _)| id.as_str()).collect();
    let action = if tickets.iter().all(|(_, delivered, _)| *delivered) {
        "told"
    } else {
        "commented"
    };
    Ok(Told::Done(format!("{action} {}", names.join(", "))))
}

/// Comments on every ticket, and marks each one `mark`ed for delivery, and each one marked
/// urgent as urgent too, in one batch. The comment's number is the next after the ticket's last,
/// which the batch's version preconditions keep true; a ticket that changed meanwhile is read
/// again. Returns each ticket's new comment number, in order.
fn write(
    store: &mut dyn TellStore,
    tickets: &[(TicketId, bool, bool)],
    text: &str,
) -> Result<Vec<u64>> {
    let mut last = Error::Conflict("not attempted".to_owned());
    for _ in 0..ATTEMPTS {
        let mut request = BatchRequest::default();
        let mut numbers = Vec::new();
        for (id, mark, urgent) in tickets {
            let detail = store.ticket(id)?;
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
        match store.batch(&request) {
            Ok(()) => return Ok(numbers),
            Err(error @ Error::Conflict(_)) => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

/// The metadata that marks comment `n` for delivery: `tell`, and for an urgent tell also
/// `tell_now`.
fn tell_meta(n: u32, urgent: bool) -> BTreeMap<String, serde_json::Value> {
    let mut meta = BTreeMap::from([(TELL_KEY.to_owned(), serde_json::Value::from(n))]);
    if urgent {
        meta.insert(TELL_NOW_KEY.to_owned(), serde_json::Value::from(n));
    }
    meta
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A told comment asks for a reply on the ticket that names the comment, plain or urgent.
    #[test]
    fn a_told_comment_asks_the_worker_to_reply() {
        let ticket = TicketId::new("T.1").unwrap();
        let reply = "Reply now with `ignite ticket comment T.1 \"<reply>\"`: say that you saw \
                     comment 3 and what you will do next.";
        assert_eq!(
            told_text(&ticket, 3, "Rebase first.", false),
            format!("Message about T.1: Rebase first.\n\n{reply}")
        );
        assert_eq!(
            told_text(&ticket, 3, "Stop.", true),
            format!(
                "Urgent order about T.1, sent with `ignite tell --now`. Do this before anything \
                 else: Stop.\n\n{reply}"
            )
        );
    }
}
