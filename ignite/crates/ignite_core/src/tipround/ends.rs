//! Tip rounds that ended without a verdict, as a machine reports them with its heartbeat.
//!
//! The hub learns a machine's current round only from [`super::TipActivity`], so a tip loop that
//! keeps starting rounds which end in an error looks alive. On 2026-12-09 every macOS round on
//! one machine ended for half an hour with "conflict: no landing tree became available for the
//! check run", because another run held the landing trees, and the master-lag worker read the
//! loop as healthy. The master-lag and freeze tickets now name such a machine.

use serde::{Deserialize, Serialize};

use crate::ids::Handle;
use crate::time::Timestamp;

/// How many of the newest rounds without a verdict a heartbeat carries.
pub const ENDS_KEPT: usize = 5;

/// How many rounds in a row must end without a verdict before a ticket names the machine. One
/// such round happens whenever a round is cut off once; two in a row means the loop is stuck.
pub const ENDS_REPORTED: u32 = 2;

/// One tip round that ended without a verdict: it gave up with an error, such as a conflict, or
/// its verb process died.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipRoundEnd {
    pub handle: Handle,
    /// When the round ended.
    pub at: Timestamp,
    /// The first line of its reply, such as "conflict: no landing tree became available for the
    /// check run".
    pub line: String,
}

/// The rounds a machine ran since its last round that reached a verdict, all of which ended
/// without one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipRoundsWithoutVerdict {
    pub count: u32,
    /// When the oldest of them ended.
    pub since: Timestamp,
    /// The newest of them, newest first, at most [`ENDS_KEPT`].
    pub last: Vec<TipRoundEnd>,
}

impl TipRoundsWithoutVerdict {
    /// The streak at the newest end of `rounds`, which lists a machine's finished rounds newest
    /// first, each with the line it ended with when it reached no verdict and `None` when it did.
    /// `None` when the newest round reached a verdict or there are no rounds.
    pub fn from_newest(
        rounds: impl IntoIterator<Item = (Handle, Timestamp, Option<String>)>,
    ) -> Option<Self> {
        let mut streak: Option<Self> = None;
        for (handle, at, line) in rounds {
            let Some(line) = line else { break };
            let streak = streak.get_or_insert_with(|| Self {
                count: 0,
                since: at,
                last: Vec::new(),
            });
            streak.count += 1;
            streak.since = at;
            if streak.last.len() < ENDS_KEPT {
                streak.last.push(TipRoundEnd { handle, at, line });
            }
        }
        streak
    }

    /// Whether a ticket names the machine: at least [`ENDS_REPORTED`] rounds in a row.
    pub fn reported(&self) -> bool {
        self.count >= ENDS_REPORTED
    }

    /// The streak in one sentence, as the master-lag and freeze tickets list it.
    pub fn line(&self, machine: &str) -> String {
        let last = self.last.first().map_or_else(String::new, |end| {
            format!(", last: {} ({} at {})", end.line, end.handle, end.at)
        });
        format!(
            "Tip rounds on {machine} ended without a verdict: {} since {}{last}",
            self.count, self.since
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(n: u32, line: Option<&str>) -> (Handle, Timestamp, Option<String>) {
        (
            Handle::new(format!("T-{n}")).unwrap(),
            Timestamp::from_millis(i64::from(n) * 60_000),
            line.map(str::to_owned),
        )
    }

    #[test]
    fn the_streak_stops_at_the_newest_round_with_a_verdict() {
        let conflict = "conflict: no landing tree became available for the check run";
        let streak = TipRoundsWithoutVerdict::from_newest([
            round(9, Some(conflict)),
            round(8, Some(conflict)),
            round(7, None),
            round(6, Some(conflict)),
        ])
        .unwrap();
        assert_eq!(streak.count, 2);
        assert_eq!(streak.since, Timestamp::from_millis(480_000));
        assert!(streak.reported());
        assert!(
            streak
                .line("jarvis")
                .starts_with("Tip rounds on jarvis ended without a verdict: 2 since")
        );
        assert!(streak.line("jarvis").contains(conflict));
        assert_eq!(
            TipRoundsWithoutVerdict::from_newest([round(3, None), round(2, Some(conflict))]),
            None
        );
    }
}
