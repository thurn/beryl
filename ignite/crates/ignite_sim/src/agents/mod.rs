//! The simulator's `agents` part: workers, dispatch of ready tickets to them, the replay of each
//! claim's recorded commands, fix loops after a failed gate, and the supply of tickets.
//!
//! Assumptions: none yet. The contract stub does nothing with any event.

use crate::events::{Effects, Event, Part};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

/// The agents part.
#[derive(Debug, Default)]
pub struct Agents {}

impl Agents {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        Agents {}
    }
}

impl Part for Agents {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
