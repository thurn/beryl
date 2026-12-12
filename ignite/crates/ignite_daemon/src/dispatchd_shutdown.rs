//! Carrying out this machine's planned shutdown (see [`ignite_core::shutdown`]).
//!
//! The hub drains the machine and ends the shutdown when it is back. The daemon does the steps
//! that need its own sessions, on each heartbeat reply whose fleet notice carries a shutdown:
//!
//! - From the wrap-up time it tells each session holding a ticket here, once, to land or
//!   release before the deadline, as `ignite tell` would. Comments reach a CLI worker at its
//!   next turn and a desktop session as a `changed` line.
//! - From the deadline it stops each session still holding a ticket here, as `ignite pool stop`
//!   does: the work is saved, the ticket is open for other machines, and the release is not
//!   counted against the ticket. A session that is landing, releasing or closing is left to
//!   finish.
//! - Once nothing is held after the deadline, it says once that the machine is ready to
//!   reboot, which the sender loop posts as a desktop notification.
//!
//! What it has done is kept in the local database, so a daemon restart does not tell a session
//! twice or notify twice.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use ignite_core::ids::TicketId;
use ignite_core::protocol::hub::{HeartbeatReply, ReleaseCause};
use ignite_core::protocol::tell::{self as shared, Target, Tell, Told};
use ignite_core::shutdown::{Shutdown, local_text};
use ignite_store::local::pool as settings;

use super::HeadlessDispatch;
use super::shed::TakeBack;
use super::tell::HubStore;
use crate::server::Context;

const KEY: &str = "shutdown";

/// What the daemon has done for the shutdown due at `at`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Progress {
    at: Option<ignite_core::time::Timestamp>,
    told: BTreeSet<TicketId>,
    ready: bool,
}

/// The title and text of the notification that the machine may now reboot.
pub struct Ready {
    pub title: String,
    pub text: String,
}

impl HeadlessDispatch {
    /// Acts on the shutdown a heartbeat's reply carries, with times in the local time
    /// `offset_minutes` east of UTC. Returns the notification to post once the machine holds
    /// nothing after its deadline.
    pub fn heard_shutdown(
        &self,
        ctx: &Context,
        reply: &HeartbeatReply,
        offset_minutes: i32,
    ) -> Option<Ready> {
        let shutdown = reply.fleet.as_ref()?.shutdown?;
        let now = ctx.clock.now();
        if now < shutdown.wrap_up_from() {
            return None;
        }
        let mut progress = self.progress();
        if progress.at != Some(shutdown.at) {
            progress = Progress {
                at: Some(shutdown.at),
                ..Progress::default()
            };
        }
        let deadline = local_text(shutdown.at, offset_minutes);
        let due = now >= shutdown.at;
        for (session, ticket) in self.host.ticket_holders() {
            if due {
                self.stop_for_shutdown(&session, &ticket, &deadline);
            } else if !progress.told.contains(&ticket) {
                match tell(ctx, &ticket, shutdown, &deadline) {
                    Ok(()) => {
                        eprintln!("ignite: told {session} on {ticket} to wrap up by {deadline}");
                        progress.told.insert(ticket);
                    }
                    Err(error) => {
                        eprintln!("ignite: {session} on {ticket} was not told to wrap up: {error}");
                    }
                }
            }
        }
        let ready = due && !progress.ready && self.host.ticket_holders().is_empty();
        progress.ready |= ready;
        self.save_progress(&progress);
        ready.then(|| Ready {
            title: "Ready to reboot".to_owned(),
            text: format!(
                "This machine's shutdown at {deadline} has passed and it holds no tickets. Their \
                 work was saved for other machines. It takes work again once it has rebooted."
            ),
        })
    }

    fn stop_for_shutdown(
        &self,
        session: &ignite_core::ids::SessionId,
        ticket: &TicketId,
        deadline: &str,
    ) {
        let reason = format!(
            "Stopped by Ignite: this machine shuts down at {deadline} for a reboot. The work is \
             saved, and the ticket is open for another machine. Nothing is wrong with the \
             ticket."
        );
        let back = TakeBack {
            told: format!("refused  you were stopped: {reason}"),
            reason: &reason,
            cause: ReleaseCause::Stopped,
            discard: false,
        };
        let mut notes = Vec::new();
        match self.take_back(session, ticket, &back, &mut notes) {
            Ok(()) => {
                self.forget_taken(&[(ticket.clone(), session.clone())]);
                eprintln!("ignite: stopped {session} on {ticket} for the shutdown at {deadline}");
            }
            Err(error) => eprintln!("ignite: {session} on {ticket} not stopped yet: {error}"),
        }
        for note in notes {
            eprintln!("ignite: {note}");
        }
    }

    fn progress(&self) -> Progress {
        self.pool().with_database(|conn| {
            settings::setting(conn, KEY)
                .ok()
                .flatten()
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default()
        })
    }

    fn save_progress(&self, progress: &Progress) {
        let saved = serde_json::to_string(progress).ok().map(|json| {
            self.pool()
                .with_database(|conn| settings::set_setting(conn, KEY, Some(&json)))
        });
        if let Some(Err(error)) = saved {
            eprintln!("ignite: the shutdown's progress was not saved: {error}");
        }
    }
}

/// Comments on `ticket` that its machine goes down at `deadline`, and delivers the comment to
/// the CLI worker that holds it.
fn tell(
    ctx: &Context,
    ticket: &TicketId,
    shutdown: Shutdown,
    deadline: &str,
) -> ignite_core::traits::Result<()> {
    let minutes = (shutdown.at.seconds_since(ctx.clock.now()) / 60.0).ceil();
    let text = format!(
        "This machine shuts down at {deadline} (in about {minutes} minutes) for a reboot. Land \
         the ticket before then if it can pass the gate in time. Otherwise commit what you have \
         and run `ignite release -m \"<where the work stands>\"`, so that another machine can \
         continue it. At the deadline Ignite stops any session still holding a ticket here and \
         saves its work."
    );
    let tell = Tell {
        target: Target::One(ticket.as_str()),
        text: &text,
        now: false,
    };
    match shared::tell(&mut HubStore(ctx.hub.as_ref()), None, tell)? {
        Told::Refused(text) => Err(ignite_core::traits::Error::Conflict(text)),
        Told::Done(_) | Told::Urgent { .. } => Ok(()),
    }
}
