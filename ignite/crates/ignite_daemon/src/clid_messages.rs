//! The daemon queues each `ignite tell`, stall reminder, and wake-up for a CLI session in
//! `cli_messages`. The next turn's prompt includes undelivered messages in the order they
//! were queued ([`prompt`]).
//!
//! - [`CliDaemon::queue_message`] queues one. A session inside `ignite wait` has the wait ended
//!   with a reply that says a message is waiting, as a desktop session's is: the reply is tool
//!   output, which agents treat as data, so it does not carry the text.
//! - An urgent message (`ignite tell --now`, or any tell from the holder of an incident or
//!   justiciar ticket) ends the running turn's process group so the next turn starts with it.
//!   While the session is landing, the message waits for the turn to end.
//! - The turn that carries a message is recorded with `cli_slots::record_turn_start`, which
//!   marks the message delivered in the same transaction. A turn that printed no line never
//!   showed its prompt to the worker, so its messages are put back when it ends (see `end`).

use ignite_core::cli::SlotState;
use ignite_core::ids::SessionId;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::traits::{Error, Result};
use ignite_store::local::cli_slots as store;
use ignite_store::local::rows::CliMessage;

use super::{CliDaemon, slot_of};

/// What queueing a message did, so `ignite tell --now` can report it instead of promising it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// An urgent message ended the running turn's processes, and the next turn opens with it.
    TurnEnded,
    /// An urgent message found the turn running, but no process of it to end, as when its
    /// supervisor has not started the program yet. The message waits for the turn to end.
    NoProcess,
    /// An urgent message found the session landing, so it waits for the turn to end.
    Landing,
    /// No turn was running (or the message was not urgent), so the message waits for the next
    /// turn. A session inside `ignite wait` had the wait ended.
    Queued,
}

impl Delivery {
    /// What the session's daemon did, as the end of a sentence about the session.
    pub fn describe(self) -> &'static str {
        match self {
            Delivery::TurnEnded => "ended its running turn; its next turn opens with the message",
            Delivery::NoProcess => {
                "found no process of its running turn to end; the message opens the turn after it"
            }
            Delivery::Landing => {
                "left its turn running because it is landing; the message opens the turn after it"
            }
            Delivery::Queued => "found no running turn; the message opens its next turn",
        }
    }
}

/// The prompt of a turn that delivers `messages`, in order, one paragraph each; `None` for no
/// messages.
pub fn prompt(messages: &[String]) -> Option<String> {
    (!messages.is_empty()).then(|| messages.join("\n\n"))
}

impl CliDaemon {
    /// Queues `text` for `session`'s next turn, then makes sure the session sees it: an urgent
    /// message ends the running turn; otherwise a session inside `ignite wait` has the wait
    /// ended. Returns what it did. Fails when the session has no CLI slot.
    pub(super) fn queue_message(
        &self,
        session: &SessionId,
        text: &str,
        urgent: bool,
    ) -> Result<Delivery> {
        let row = self
            .row(session)?
            .ok_or_else(|| Error::NotFound(format!("{session} has no CLI slot")))?;
        let message = CliMessage {
            id: 0,
            session: session.to_string(),
            ticket: row.ticket.clone(),
            text: text.to_owned(),
            urgent: i64::from(urgent),
            queued_at: Some(self.now().to_string()),
            delivered_turn: None,
        };
        self.database(|conn| store::queue_message(conn, &message))?;
        let slot = slot_of(&row);
        let landing =
            urgent && slot.state == SlotState::Running && self.host.ending_ticket(session);
        if urgent && slot.state == SlotState::Running && !landing {
            return Ok(if self.turns.end(session, slot.turn)? {
                super::lock(&self.cut).insert((session.clone(), slot.turn));
                Delivery::TurnEnded
            } else {
                Delivery::NoProcess
            });
        }
        let notice = match &row.ticket {
            Some(ticket) => format!("{ticket} has a message for you. End your turn to receive it."),
            None => "You have a message. End your turn to receive it.".to_owned(),
        };
        self.host
            .interrupt(session, Reply::text(Exit::Success, notice));
        Ok(if landing {
            Delivery::Landing
        } else {
            Delivery::Queued
        })
    }
}
