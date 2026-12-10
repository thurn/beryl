//! `POST /release` and `POST /close`, and why a ticket was given back, which decides whether
//! the hub counts the release against the ticket.

use serde::{Deserialize, Serialize};

use crate::ids::{MachineId, Seq, SessionId, TicketId, TreeId};
use crate::protocol::tickets::{Status, Ticket};
use crate::time::Timestamp;

/// `POST /release`: a session gives a ticket back without landing it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub ticket: TicketId,
    pub machine: MachineId,
    pub session: SessionId,
    /// The note: why the ticket was given back and the exact state it was left in.
    pub reason: String,
    /// An operating system, a machine name to pin, `person` to add `needs:person`, or a `needs:<capability>` label.
    #[serde(default)]
    pub needs: Option<String>,
    /// The branch on the remote where the release saved the tree's work.
    #[serde(default)]
    pub branch: Option<String>,
    /// The paths the saved branch changes since it forked from the integration branch. The hub
    /// records them with the branch as the ticket's `saved_files`, which cloud dispatch checks
    /// against `[pool.cloud] refuse_paths`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// The number of commits on the saved branch beyond the integration branch. Zero confirms
    /// that refreshing the ref saved no work, even if the ticket already had a saved ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_commits: Option<u32>,
    /// Why the ticket was given back, which decides whether the hub counts the release.
    #[serde(default)]
    pub cause: ReleaseCause,
    /// The lease a daemon observed before saving an absent worker's work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<ClaimRecovery>,
    /// `ignite release --hold-until`: keep the ticket from the pool until a time or until the
    /// landings freeze ends, so a worker told to pause is not followed by another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<ReleaseHold>,
}

/// How long a released ticket is kept from the pool. Without a hold, the next idle worker may
/// claim it at once. In December 2026 an operator told a worker to stop because its ticket could
/// not land during a landings freeze; the worker released, and another worker claimed the
/// ticket 51 seconds later and spent about five more machine-hours on checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseHold {
    /// Defer the ticket until this time.
    Until(Timestamp),
    /// Defer the ticket while an emergency that refuses its landing is in force. The hub ends
    /// the hold when that emergency ends or lapses.
    Freeze,
}

impl ReleaseHold {
    /// Reads `--hold-until`: `freeze`, or an RFC 3339 time such as 2026-12-06T09:00:00Z.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text == "freeze" {
            return Ok(ReleaseHold::Freeze);
        }
        Timestamp::parse(text)
            .map(ReleaseHold::Until)
            .map_err(|error| format!("--hold-until takes `freeze` or an RFC 3339 time: {error}"))
    }
}

/// A ticket version identifies the claim even if the same session claims it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRecovery {
    pub tree: TreeId,
    pub version: Seq,
}

impl ClaimRecovery {
    #[must_use]
    pub fn matches_claim(&self, ticket: &Ticket, machine: &MachineId, session: &SessionId) -> bool {
        ticket.status == Status::InProgress
            && ticket.assignee.as_deref() == Some(session.as_str())
            && ticket.machine.as_ref() == Some(machine)
            && ticket.tree.as_ref() == Some(&self.tree)
            && ticket.version == self.version
    }
}

/// `POST /close`: `ignite close` closes a ticket that needs no landing and frees its worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Close {
    pub ticket: TicketId,
    pub machine: MachineId,
    pub session: SessionId,
    pub reason: String,
}

/// Why a ticket was released. The hub counts a release that says something about the ticket
/// itself, a worker giving up or Ignite taking the ticket back from a worker, and two counted
/// releases by different sessions stop the hub offering the ticket until a justiciar has looked
/// at it. A release caused by the worker's circumstances (its plan limit, a hold on its app, its
/// machine going offline, its cloud container's setup, an emergency, a machine holding more
/// build tickets than its limit, a person stopping that one worker) is not counted, because the
/// next worker would not meet the same obstacle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReleaseCause {
    /// The worker ran `ignite release` itself. A daemon built before causes were sent says
    /// nothing, which is read as this.
    #[default]
    GaveUp,
    /// Ignite took the ticket back: the worker stopped twice without landing or releasing, it
    /// stalled, or its turns were interrupted too many times in a row.
    TakenBack,
    /// The worker's plan limit was reached.
    PlanLimit,
    /// The worker's app was put on hold on its machine, for example because it was logged out.
    CliHold,
    /// The worker's machine went offline.
    Offline,
    /// The machine is reporting, but the worker has no resumable slot.
    WorkerGone,
    /// An emergency pause ended the work.
    Emergency,
    /// A landings-only emergency refused the landing. Dispatch waits until the ticket can land.
    LandingFreeze,
    /// The freeze recovery owner returned the ticket to upkeep while tip verification runs.
    AwaitTip,
    /// The machine held more build tickets than its limit, and `ignite pool shed` or the
    /// daemon's automatic shedding took this one back (see `ignite_core::protocol::hub::shed`).
    Shed,
    /// The operator, an incident commander or a justiciar ended this worker with
    /// `ignite pool stop` (see `ignite_core::protocol::hub::stop`). It is about the worker, not
    /// the ticket.
    Stopped,
    /// The cloud launcher gave back the ticket of a session it launched that never ran
    /// `ignite start`. The hub puts a cloud ticket in progress when its session launches, so a
    /// launch that fails is released like a claim; the failure was the cloud's, not the ticket's.
    NotStarted,
    /// A cloud session's preflight in `ignite start` failed for a reason in the container, not
    /// in the ticket: a missing or oversized build pack, a calibrated runtime whose listing
    /// failed, or a product the listing needs that would not build. Another container (or the
    /// same one after its setup is fixed) would not meet the ticket the same way.
    CloudEnvironment,
    /// A cause a newer build sent that this one does not know. It is not counted.
    #[serde(other)]
    Unknown,
}

/// The ticket metadata key holding the [`LastHolder`] of a released ticket.
pub const LAST_HOLDER_KEY: &str = "last_holder";

/// The CLI session that last held a ticket and gave it back without closing it: it parked the
/// ticket for tip verification, released it without the release counting against the ticket,
/// or landed under it while the ticket stayed open. For a few minutes dispatch offers the
/// ticket only to that machine and provider, and names the session in the reservation, so the
/// daemon continues the session's transcript instead of starting a new session that reads the
/// ticket and its guides from scratch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastHolder {
    pub session: SessionId,
    pub machine: MachineId,
    /// The machine's name in lower case, as `machine:` pins name it.
    pub name: String,
    pub provider: String,
}

impl ReleaseCause {
    /// Whether a release with this cause leaves a session worth continuing: the worker parked
    /// the ticket or gave it back itself, rather than being stopped, shed, stalled or cut off.
    /// The hub also requires that the release did not count against the ticket, because a
    /// worker that gave up on it is better replaced by a fresh one.
    #[must_use]
    pub fn continuable(self) -> bool {
        matches!(
            self,
            ReleaseCause::GaveUp | ReleaseCause::AwaitTip | ReleaseCause::LandingFreeze
        )
    }

    /// Whether the release says something about the ticket, so that the hub counts it.
    #[must_use]
    pub fn counts(self) -> bool {
        matches!(self, ReleaseCause::GaveUp | ReleaseCause::TakenBack)
    }

    /// The cause as it is stored and sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ReleaseCause::GaveUp => "gave-up",
            ReleaseCause::TakenBack => "taken-back",
            ReleaseCause::PlanLimit => "plan-limit",
            ReleaseCause::CliHold => "cli-hold",
            ReleaseCause::Offline => "offline",
            ReleaseCause::WorkerGone => "worker-gone",
            ReleaseCause::Emergency => "emergency",
            ReleaseCause::LandingFreeze => "landing-freeze",
            ReleaseCause::AwaitTip => "await-tip",
            ReleaseCause::Shed => "shed",
            ReleaseCause::Stopped => "stopped",
            ReleaseCause::NotStarted => "not-started",
            ReleaseCause::CloudEnvironment => "cloud-environment",
            ReleaseCause::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ReleaseCause;

    #[test]
    fn a_hold_reads_freeze_or_a_time_and_round_trips() {
        use super::ReleaseHold;
        assert_eq!(ReleaseHold::parse("freeze"), Ok(ReleaseHold::Freeze));
        let until = ReleaseHold::parse("2026-12-06T09:00:00Z").unwrap();
        assert!(matches!(until, ReleaseHold::Until(_)));
        assert!(ReleaseHold::parse("tomorrow").is_err());
        for hold in [ReleaseHold::Freeze, until] {
            let text = serde_json::to_string(&hold).unwrap();
            assert_eq!(serde_json::from_str::<ReleaseHold>(&text).unwrap(), hold);
        }
    }

    #[test]
    fn only_a_worker_giving_up_or_ignite_taking_the_ticket_back_counts() {
        let counted: Vec<ReleaseCause> = [
            ReleaseCause::GaveUp,
            ReleaseCause::TakenBack,
            ReleaseCause::PlanLimit,
            ReleaseCause::CliHold,
            ReleaseCause::Offline,
            ReleaseCause::WorkerGone,
            ReleaseCause::Emergency,
            ReleaseCause::LandingFreeze,
            ReleaseCause::AwaitTip,
            ReleaseCause::Shed,
            ReleaseCause::Stopped,
            ReleaseCause::NotStarted,
            ReleaseCause::CloudEnvironment,
            ReleaseCause::Unknown,
        ]
        .into_iter()
        .filter(|cause| cause.counts())
        .collect();
        assert_eq!(counted, [ReleaseCause::GaveUp, ReleaseCause::TakenBack]);
    }

    #[test]
    fn a_cause_reads_back_as_written_and_an_unknown_one_is_not_counted() {
        for cause in [
            ReleaseCause::PlanLimit,
            ReleaseCause::TakenBack,
            ReleaseCause::LandingFreeze,
            ReleaseCause::AwaitTip,
            ReleaseCause::Stopped,
            ReleaseCause::NotStarted,
            ReleaseCause::CloudEnvironment,
        ] {
            let text = serde_json::to_string(&cause).unwrap();
            assert_eq!(text, format!("\"{}\"", cause.as_str()));
            assert_eq!(serde_json::from_str::<ReleaseCause>(&text).unwrap(), cause);
        }
        let newer: ReleaseCause = serde_json::from_str("\"budget\"").unwrap();
        assert_eq!(newer, ReleaseCause::Unknown);
        assert!(!newer.counts());
    }
}
