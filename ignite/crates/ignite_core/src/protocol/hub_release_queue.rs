//! The release publication queue: `POST /releases/pending` and `POST /releases/settled`.
//!
//! A landing that changes Ignite's own source decides before its push whether the landed
//! commit may move the release ref, which daemons build their executable from (see `release` in
//! the daemon's landing code). After the push it moves the ref itself. On 2026-12-04 and
//! 2026-12-05 two cloud landings passed that verdict and reached `staging`, but the remote
//! refused their push to the release ref with HTTP 403, because a cloud container's Git identity
//! may push `staging` and not the release ref. The failure was printed on the landing's
//! `release` line and nothing else remembered it, so daemons ran the old release until the next
//! fleet landing of Ignite's source moved the ref past both.
//!
//! Now the landing's [`super::Landed`] names the exact commit when the verdict passed
//! (`release`), and the hub keeps it in the landed ticket's metadata under
//! [`RELEASE_PENDING`] until a fleet machine confirms it. Each fleet daemon asks for the queue
//! (`POST /releases/pending`), publishes each commit with the same rules a landing uses, and
//! says how it ended (`POST /releases/settled`). A landing whose verdict failed, or that judged
//! no release, sends no commit, so nothing is queued for it. Cloud sessions use a listener of
//! their own and cannot reach either route.

use serde::{Deserialize, Serialize};

use crate::ids::{Commit, MachineId, TicketId};

/// The ticket metadata key that holds the landed commit still waiting to be published to the
/// release ref.
pub const RELEASE_PENDING: &str = "release_pending";

/// `POST /releases/pending`: which landed commits still wait for the release ref?
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReleasesAsk {
    pub machine: MachineId,
}

/// The commits waiting for the release ref, oldest landing first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReleases {
    #[serde(default)]
    pub pending: Vec<PendingRelease>,
}

/// One landed commit whose release verdict passed and that no machine has published yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRelease {
    pub ticket: TicketId,
    pub commit: Commit,
}

/// `POST /releases/settled`: a fleet machine published a queued commit, or found that it never
/// may be. The hub forgets the commit only when the ticket still queues this same commit, so a
/// repeat, or a report from a second machine, changes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseSettled {
    pub machine: MachineId,
    pub ticket: TicketId,
    pub commit: Commit,
    pub outcome: ReleaseOutcome,
}

/// How a queued commit was settled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum ReleaseOutcome {
    /// The release ref holds the commit: this machine moved it there, or it was already there
    /// or past it.
    Published,
    /// The commit may never be published, such as when the release ref holds a newer commit
    /// whose changes to Ignite's source the queued commit lacks. The release ref is left alone.
    Refused { reason: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_reads_back_with_its_reason() {
        let settled = ReleaseSettled {
            machine: MachineId::new("m-1").unwrap(),
            ticket: TicketId::new("T1").unwrap(),
            commit: Commit::new("a".repeat(40)).unwrap(),
            outcome: ReleaseOutcome::Refused {
                reason: "it holds b".to_owned(),
            },
        };
        let json = serde_json::to_value(&settled).unwrap();
        assert_eq!(json["outcome"]["outcome"], "refused");
        let back: ReleaseSettled = serde_json::from_value(json).unwrap();
        assert_eq!(back, settled);
    }
}
