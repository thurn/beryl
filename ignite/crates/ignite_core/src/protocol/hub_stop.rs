//! Stopping one pool worker: `ignite pool stop <ticket | session> -m <reason>`.
//!
//! A person who sees a worker doing the wrong thing (on the wrong model, or on the wrong
//! ticket) had no way to stop that one worker. `ignite tell` relies on the worker to comply at
//! its next turn, `ignite pool pause` lets running workers finish, and `ignite pool shed` only
//! takes back build tickets above a machine's limit.
//!
//! The daemon that holds the worker's tree ends the worker's turn and frees its slot, stops the
//! verbs it started, saves the tree's work on the remote (unless [`StopOrder::discard`]), and
//! releases the ticket with [`super::ReleaseCause::Stopped`], which the hub does not count
//! against the ticket. The release comment says who stopped the worker and why, and the stop
//! goes into the fleet's recent changes through `POST /shed/done`.
//! For a desktop session the daemon stops work in the selected tree, and the session can
//! continue in any other tree it holds.
//!
//! When the worker runs on another machine, `POST /stop` gives the order to the hub, which keeps
//! it for the machine that holds the ticket until that machine's next heartbeat, whose reply
//! carries it in `stops`. If the machine has no matching lease, it asks the hub to release
//! the claim the order named, keeping any work already saved on the remote.

use serde::{Deserialize, Serialize};

use super::ClaimRecovery;
use crate::ids::{SessionId, TicketId};

/// `POST /stop`: stop the worker `session`, which holds `ticket`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopOrder {
    pub ticket: TicketId,
    pub session: SessionId,
    /// Why the worker was stopped, which goes into the release comment.
    pub reason: String,
    /// Who stopped it: a session, or the operator.
    pub by: String,
    /// Release the tree without saving its work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discard: bool,
    /// The hub records the claim when accepting the order. Older orders can still stop a
    /// worker with its matching local lease.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<ClaimRecovery>,
}

impl StopOrder {
    /// The release comment when there was no local tree to save or discard.
    #[must_use]
    pub fn orphan_comment(&self) -> String {
        format!(
            "Stopped by {}: {}\n{} had no matching tree lease. Any existing saved branch was kept.",
            self.by,
            self.reason.trim(),
            self.session
        )
    }

    /// The release comment records who stopped the work and why. A release that saves the
    /// work adds the saved branch after it.
    #[must_use]
    pub fn comment(&self) -> String {
        let work = if self.discard {
            " Its work was discarded."
        } else {
            ""
        };
        let reason = self.reason.trim();
        let stop = if reason.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        let action = if self.session.is_cli() {
            format!("The worker {} was ended", self.session)
        } else {
            format!(
                "The work on {} in session {} was stopped",
                self.ticket, self.session
            )
        };
        format!(
            "Stopped by {}: {reason}{stop} {action} with `ignite pool stop`.{work}",
            self.by
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_comment_names_who_stopped_the_worker_and_why() {
        let order = StopOrder {
            ticket: TicketId::new("T.1").unwrap(),
            session: SessionId::new("cli-claude-1").unwrap(),
            reason: "wrong model ".to_owned(),
            by: "the operator".to_owned(),
            discard: true,
            claim: None,
        };
        assert_eq!(
            order.comment(),
            "Stopped by the operator: wrong model. The worker cli-claude-1 was ended with \
             `ignite pool stop`. Its work was discarded."
        );
        let json = serde_json::to_value(&order).unwrap();
        assert_eq!(serde_json::from_value::<StopOrder>(json).unwrap(), order);
    }
}
