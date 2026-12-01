//! Moving a pool worker's landing off a much slower machine: `POST /landing/move`.
//!
//! On 2026-12-01 three finished product tickets sat in landing gates on cygnus, which runs the
//! same builds and checks at about 0.13 of jarvis's speed: one gate ran for more than five hours
//! and one check of it for two and a half, while jarvis and multivac had workers free. Placement
//! keeps new tickets off a slow machine while a faster one has room, but a ticket that reached
//! the slow machine (claimed before that rule, after its 30-minute patience ran out, or released
//! and claimed again) kept its whole landing there, and every pass that lost the race for
//! `staging` rebuilt and gated again at the slow machine's speed.
//!
//! So before each gated pass, `ignite land` from a pool worker asks the hub whether a machine
//! at least twice as fast can take the landing now. When one can, the landing stops before it
//! gates, and the worker releases the ticket. The hub records the move in the ticket's
//! metadata, so that release is not counted against the ticket and its saved branch is offered
//! as finished work (a landing retry), ahead of new work, to the next machine that asks.
//! Nothing is gated or landed on the slow machine, so the faster machine's gate is the only
//! gate the change passes, as for any landing that starts there.

use serde::{Deserialize, Serialize};

use crate::ids::{MachineId, SessionId, TicketId};
use crate::machine_speed::Speed;

/// `POST /landing/move`: may this landing move to a faster machine?
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingMove {
    pub machine: MachineId,
    pub session: SessionId,
    pub ticket: TicketId,
    /// The files the rebased branch changes from the tip, which decide the check families the
    /// machine that takes the landing must run.
    pub files: Vec<String>,
}

/// The faster machine the landing moves to; `None` keeps it here.
///
/// On 2026-12-01 a landing gated on cygnus at 0.11 of jarvis's speed while jarvis was idle, and
/// the hub's reply was only `{}`, so nobody could tell which condition kept it there. A reply
/// that keeps the landing now says why: `stays` when the landing may not move at all, and
/// `passed_over` for each other machine that could not take it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingMoveReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<MoveTarget>,
    /// Why the landing may not leave this machine for any other, such as a pin to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stays: Option<String>,
    /// Each other machine that could not take the landing, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed_over: Vec<PassedOver>,
}

/// A machine that could not take the landing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassedOver {
    pub machine: String,
    /// Why, as a phrase that follows the machine's name, such as "has no free build slot".
    pub reason: String,
}

impl LandingMoveReply {
    /// Why a landing that does not move stays here, as one line: `None` when it moves, or
    /// when the hub gave no reason (a hub older than the reasons).
    #[must_use]
    pub fn stays_line(&self) -> Option<String> {
        if self.to.is_some() {
            return None;
        }
        if let Some(reason) = &self.stays {
            return Some(reason.clone());
        }
        if self.passed_over.is_empty() {
            return None;
        }
        let machines = self
            .passed_over
            .iter()
            .map(|passed| format!("{} {}", passed.machine, passed.reason))
            .collect::<Vec<_>>();
        Some(format!(
            "no faster machine can take the landing now: {}",
            machines.join("; ")
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveTarget {
    /// The faster machine's name.
    pub machine: String,
    pub speed: Speed,
    /// The asking machine's speed.
    pub here: Speed,
}

impl MoveTarget {
    /// The reply lines of the landing that stops so that `ticket` lands on the faster machine.
    #[must_use]
    pub fn lines(&self, ticket: &TicketId) -> Vec<(String, String)> {
        vec![
            (
                "moved".to_owned(),
                format!(
                    "{} runs checks at speed {} and this machine at {}, and it has room, so \
                     {ticket} lands there; nothing was gated here",
                    self.machine, self.speed, self.here
                ),
            ),
            (
                "next".to_owned(),
                format!(
                    "ignite release -m \"Landing moved to {}, a faster machine\"; the release is \
                     not counted, and the saved work is offered first to the next machine that \
                     asks",
                    self.machine
                ),
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_without_a_target_keeps_the_landing_and_reads_from_an_empty_object() {
        let reply: LandingMoveReply = serde_json::from_str("{}").unwrap();
        assert_eq!(reply, LandingMoveReply::default());
        assert_eq!(serde_json::to_string(&reply).unwrap(), "{}");
        assert_eq!(reply.stays_line(), None);
    }

    #[test]
    fn a_kept_landing_names_each_machine_passed_over() {
        let reply = LandingMoveReply {
            passed_over: vec![
                PassedOver {
                    machine: "jarvis".to_owned(),
                    reason: "has no free build slot".to_owned(),
                },
                PassedOver {
                    machine: "multivac".to_owned(),
                    reason: "is off".to_owned(),
                },
            ],
            ..LandingMoveReply::default()
        };
        assert_eq!(
            reply.stays_line().as_deref(),
            Some(
                "no faster machine can take the landing now: jarvis has no free build slot; \
                 multivac is off"
            )
        );
    }
}
