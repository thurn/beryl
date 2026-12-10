//! The emergency check of a landing, made when it starts and again once it holds the staging
//! lease, just before it pushes (see [`crate::emergency::refusing_landing`]).
//!
//! A landing refused at the push exits with code 6, as one refused at the start does, or with
//! code 4 when nobody could say whether an emergency is in force. Its gate
//! passed, and the checks it ran are in the result cache, so `ignite land` once the emergency
//! is over runs only what the commits landed meanwhile touch, and nothing when they touch
//! nothing.

use std::fmt::Write as _;

use ignite_core::ids::{SessionId, TicketId};
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::protocol::emergency::EmergencyHeard;

use super::env::TicketTree;
use super::{Landing, Stop, line};
use crate::emergency::PushCheck;
use crate::server::Context;

impl Landing {
    /// What the emergency check heard when no emergency refuses this landing, or `Err` with the
    /// refusal. `gated` says the gate has passed.
    pub(super) fn refuse_if_frozen(
        &self,
        ctx: &Context,
        held: &TicketTree,
        session: &SessionId,
        ticket: &TicketId,
        gated: bool,
    ) -> Result<EmergencyHeard, Stop> {
        let db = self.emergency_db.as_deref();
        let mut lines = Vec::new();
        let mut reply =
            match crate::emergency::refusing_landing(ctx, db, &held.tree, session, ticket) {
                PushCheck::Clear(heard) => return Ok(heard),
                PushCheck::Refused(emergency) => crate::emergency::refusal_reply(&emergency),
                PushCheck::Unknown(error) => {
                    lines.push(line("error", error));
                    Reply::text(
                        Exit::Unreachable,
                        "failed   the hub did not say whether an emergency is in force, and \
                         this machine has never heard from it, so the landing did not push",
                    )
                }
            };
        let unknown = reply.exit == Exit::Unreachable;
        if gated {
            lines.push(line(
                "kept",
                "the gate passed but nothing was pushed; its results are kept, so landing \
                 again runs only what the commits landed meanwhile touch",
            ));
        }
        lines.push(line(
            "next",
            next_after_refusal(unknown, super::publish::is_cloud(ctx)),
        ));
        for (label, value) in lines {
            let _ = write!(reply.text, "\n{label:<8} {value}");
        }
        Err(Box::new(reply))
    }
}

/// The `next` line of a refused landing. `unknown` says nobody could tell whether an emergency
/// is in force, and `cloud` that this is a cloud session's daemon.
///
/// A cloud session that waits out a freeze keeps one of the cloud's few session slots for as
/// long as the freeze lasts, which on 2026-12-10 was about 45% of the cloud's slot-hours. A
/// release with `--hold-until freeze` loses nothing: the hub keeps the saved branch, holds the
/// ticket from every worker until the freeze ends, and gives the slot to another ticket. So a
/// cloud session is told only to release. `ignite wait emergency` still works there, for an
/// operator who tells a session to wait. On a fleet machine a waiting worker costs one of many,
/// so it keeps both choices.
fn next_after_refusal(unknown: bool, cloud: bool) -> &'static str {
    if unknown {
        "ignite land again once the hub answers"
    } else if cloud {
        "ignite release --hold-until freeze -m \"<note>\"; the hub keeps the branch and \
         returns the ticket to the pool when the freeze ends, and landing again then runs only \
         what the commits landed meanwhile touch"
    } else {
        "ignite wait emergency, then ignite land; or ignite release, which keeps the branch \
         for a retry once the emergency ends"
    }
}
