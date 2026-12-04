//! The emergency check of a landing, made when it starts and again once it holds the staging
//! lease, just before it pushes (see [`crate::emergency::refusing_landing`]).
//!
//! A landing refused at the push exits with code 6, as one refused at the start does. Its gate
//! passed, and the checks it ran are in the result cache, so `ignite land` once the emergency
//! is over runs only what the commits landed meanwhile touch, and nothing when they touch
//! nothing.

use std::fmt::Write as _;

use ignite_core::ids::{SessionId, TicketId};

use super::env::TicketTree;
use super::{Landing, Stop, line};
use crate::server::Context;

impl Landing {
    /// `Err` with the refusal when an emergency in force refuses this landing. `gated` says the
    /// gate has passed.
    pub(super) fn refuse_if_frozen(
        &self,
        ctx: &Context,
        held: &TicketTree,
        session: &SessionId,
        ticket: &TicketId,
        gated: bool,
    ) -> Result<(), Stop> {
        let db = self.emergency_db.as_deref();
        let Some(emergency) =
            crate::emergency::refusing_landing(ctx, db, &held.tree, session, ticket)
        else {
            return Ok(());
        };
        let mut reply = crate::emergency::refusal_reply(&emergency);
        let mut lines = Vec::new();
        if gated {
            lines.push(line(
                "kept",
                "the gate passed but nothing was pushed; its results are kept, so landing \
                 again after the emergency runs only what the commits landed meanwhile touch",
            ));
        }
        lines.push(line(
            "next",
            "ignite wait emergency, then ignite land; or ignite release, which keeps the \
             branch for a retry once the emergency ends",
        ));
        for (label, value) in lines {
            let _ = write!(reply.text, "\n{label:<8} {value}");
        }
        Err(Box::new(reply))
    }
}
