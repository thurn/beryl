//! The simulator's `builds` part: trees, the cost of building each product in a tree, and the
//! result cache, which answers a check whose inputs it has seen.
//!
//! Assumptions: none yet. The contract stub does nothing with any event.

use crate::events::{Effects, Event, Part};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

use crate::events::{CommitId, TreeId};
/// The builds part.
#[derive(Debug, Default)]
pub struct Builds {}

impl Builds {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        Builds {}
    }

    /// CPU seconds, on a machine of speed 1.0, to bring `product` up to date in `tree` at
    /// `commit`.
    pub fn build_cost(&self, _product: &str, _tree: TreeId, _commit: CommitId) -> f64 {
        0.0
    }
}

impl Part for Builds {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
