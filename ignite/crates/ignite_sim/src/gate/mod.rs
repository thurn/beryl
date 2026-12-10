//! The simulator's `gate` part: landing gates (the checks chosen by score for a change) and landing
//! onto `staging`.
//!
//! Assumptions: none yet. The contract stub does nothing with any event.

use crate::events::{Effects, Event, Part};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

/// The gate part.
#[derive(Debug, Default)]
pub struct Gate {}

impl Gate {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        Gate {}
    }
}

impl Part for Gate {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
