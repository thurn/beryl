//! Moving a pool worker's landing off a much slower machine before it gates (see
//! `ignite_core::protocol::hub::landing_move`).
//!
//! Before each pass that runs the gate, the landing asks the hub whether a machine at least
//! twice as fast can take it now. When one can, the landing stops before it builds or gates
//! anything, and its reply tells the worker to release the ticket; the hub has already recorded
//! the move, so that release is not counted and its saved work is offered first to the next
//! machine that asks. A hub that cannot be reached, or that does not know the route, keeps the
//! landing here: moving it is only ever faster, never needed for a correct landing. A landing
//! the hub keeps prints the hub's reason as a `stays` step, which also goes to the verb's log,
//! so a landing that stays on a slow machine says why.

use ignite_core::ids::{SessionId, TicketId};
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::landing_move::LandingMove;

use super::{Stop, stop};
use crate::server::Context;
use crate::steps;

/// Stops the landing when the hub moves it to a faster machine.
pub(super) fn refuse_if_moved(
    ctx: &Context,
    session: &SessionId,
    ticket: &TicketId,
    changed: &[String],
) -> Result<(), Stop> {
    if !session.is_cli() {
        return Ok(());
    }
    steps::step("asking the hub whether a faster machine can take the landing");
    let ask = LandingMove {
        machine: ctx.machine.clone(),
        session: session.clone(),
        ticket: ticket.clone(),
        files: changed.to_vec(),
    };
    match ctx.hub.landing_move(&ask) {
        Ok(reply) => {
            if let Some(to) = &reply.to {
                return Err(stop(Exit::Conflict, &to.lines(ticket)));
            }
            if let Some(stays) = reply.stays_line() {
                steps::step(format!("stays here: {stays}"));
                eprintln!("ignite: {ticket}'s landing stays here: {stays}");
            }
            Ok(())
        }
        Err(error) => {
            // On 2026-12-01 a landing stayed on a slow machine and nothing said why. A failed ask
            // is shown as a step as well as logged, so it is not mistaken for a hub that kept
            // the landing.
            steps::step(format!(
                "stays here: the hub could not be asked to move it: {error}"
            ));
            eprintln!("ignite: whether {ticket}'s landing can move was not asked: {error}");
            Ok(())
        }
    }
}
