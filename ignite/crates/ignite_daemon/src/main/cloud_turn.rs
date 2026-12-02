//! `ignite turn-ended` in a cloud session: the turn-end rule of `ignite guide cloud-worker`.
//!
//! A cloud worker that ended its turn holding its ticket with nothing running used to be caught
//! only by the launcher's silence rule (`cloud_launch`): a wake message after 30 minutes and the
//! ticket taken back 30 minutes later, with no note from the worker. The repository's `Stop` hook
//! now calls this verb when the container holds a cloud session file, and it decides as the
//! fleet's `turn-ended` (`dispatchd_turn`) does for a desktop worker:
//!
//! - `pass` when the session named is not this container's session, holds no ticket, or has
//!   something running: an `ignite` verb of the session (which runs in the daemon of the command
//!   that started it, the one this request reaches while that command lives), or a live process
//!   under the session's own process (`--parent`), such as a background Bash command, which the
//!   harness wakes the worker for when it exits.
//! - `block` at the first stop with the ticket held and nothing running, with the same text a
//!   fleet worker gets.
//! - `released` at the second stop (`--again`): the ticket is given back through the cloud
//!   listener's release route with its tree's work saved and the worker's last message as the
//!   note, as `ignite release` in the container does.
//!
//! Titles do not apply: a cloud session has no desktop app metadata to read a ⛔ title from.

use std::sync::{Arc, OnceLock, Weak};

use ignite_core::cli::decide::{block_text, release_reason};
use ignite_core::ids::{SessionId, TicketId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::hub::ReleaseCause;

use crate::claim::Claims;
use crate::server::{Context, Server, Verb};
use crate::trees::{Kind, Trees};

/// `ignite turn-ended --session <id> [--again] [--note <text>] [--parent <pid>]` in a cloud
/// session's daemon.
pub struct CloudTurnEndedVerb {
    /// The container's own session, from its session file.
    pub session: SessionId,
    pub trees: Trees,
    pub claims: Arc<Claims>,
    /// Set once the server exists, to read the session's running verbs.
    pub server: Arc<OnceLock<Weak<Server>>>,
}

/// The parsed arguments.
#[derive(Debug, Default, PartialEq)]
struct Ended {
    session: Option<String>,
    again: bool,
    note: Option<String>,
    parent: Option<u32>,
}

fn parse(args: &[String]) -> Option<Ended> {
    let mut ended = Ended::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--session" => ended.session = Some(args.next()?.clone()),
            "--again" => ended.again = true,
            "--note" => ended.note = Some(args.next()?.clone()),
            "--parent" => ended.parent = Some(args.next()?.parse().ok()?),
            _ => return None,
        }
    }
    ended.session.is_some().then_some(ended)
}

impl CloudTurnEndedVerb {
    /// The ticket the session holds a tree for.
    fn held(&self) -> Option<TicketId> {
        self.trees
            .status()
            .ok()?
            .trees
            .into_iter()
            .filter(|tree| tree.kind == Kind::Ticket && tree.state == "leased")
            .find(|tree| tree.session.as_deref() == Some(self.session.as_str()))
            .and_then(|tree| TicketId::new(tree.ticket?).ok())
    }

    /// The first verb of the session still running in this daemon.
    fn running_verb(&self) -> Option<String> {
        let server = self.server.get().and_then(Weak::upgrade)?;
        let live = server.steps().live().into_iter().find_map(|activity| {
            let crate::steps::Kind::Verb(verb) = activity.kind() else {
                return None;
            };
            (activity.work().session.as_ref() == Some(&self.session)).then(|| verb.clone())
        });
        live.or_else(|| {
            server
                .current_command(&self.session)
                .filter(|command| command.ended_at.is_none())
                .map(|command| command.verb)
        })
    }

    fn decide(&self, ctx: &Context, ended: &Ended, asker: Option<u32>) -> Reply {
        let pass = |why: &str| Reply::text(Exit::Success, format!("pass     {why}"));
        if ended.session.as_deref() != Some(self.session.as_str()) {
            return pass("not this container's cloud session");
        }
        let Some(ticket) = self.held() else {
            return pass("holds no ticket");
        };
        if let Some(verb) = self.running_verb() {
            return pass(&format!(
                "`ignite {verb}` is still running; the session can wait for it to finish"
            ));
        }
        let running = ended
            .parent
            .and_then(|parent| {
                use ignite_os::occupants::Occupants as _;
                ignite_os::Native.live_descendants(parent, asker).ok()
            })
            .unwrap_or_default();
        if !running.is_empty() {
            let pids: Vec<String> = running.iter().map(u32::to_string).collect();
            return pass(&format!(
                "the session's processes {} are still running; it is woken when they end",
                pids.join(", ")
            ));
        }
        if !ended.again {
            return Reply::text(Exit::Success, format!("block    {}", block_text(&ticket)));
        }
        let reason = release_reason(ended.note.as_deref());
        match self.claims.release_session(
            ctx,
            &self.session,
            &ticket,
            &reason,
            ReleaseCause::TakenBack,
        ) {
            Ok(()) => Reply::text(
                Exit::Success,
                format!(
                    "released {ticket} from {}; its work is saved on the remote. Stop now: do \
                     not claim it or any other ticket and do not restart its commands.",
                    self.session
                ),
            ),
            Err(error) => pass(&format!("could not release {ticket}: {error}")),
        }
    }
}

impl Verb for CloudTurnEndedVerb {
    fn name(&self) -> &'static str {
        "turn-ended"
    }

    fn needs_the_tree_lease(&self) -> bool {
        false
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        match parse(&req.args) {
            Some(ended) => self.decide(ctx, &ended, req.pid),
            None => Reply::text(
                Exit::Usage,
                "usage: ignite turn-ended --session <id> [--again] [--note <text>] [--parent <pid>]",
            ),
        }
    }
}
