//! What one turn search did, for reports and saved searches.

use serde::{Deserialize, Serialize};

/// Deterministic work and line counts for one turn search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnReport {
    pub proposal_work: u64,
    pub scoring_work: u64,
    pub completed: u64,
    pub merged: u64,
    pub reserved: u64,
    /// Scoring lines that finished the turn with greedy after an unrepresented choice.
    pub fallbacks: u64,
    /// The root kept its default because there were too few comparable scores.
    pub defaulted: bool,
    /// Root moves dropped from scoring by [`crate::Options::race`].
    #[serde(default)]
    pub dropped: u64,
    /// Scoring worlds in which every root still in the race was scored.
    #[serde(default)]
    pub worlds: u64,
}
