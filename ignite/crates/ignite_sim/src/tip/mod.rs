//! The simulator's `tip` part: tip rounds, the moves of `green` and `master`, culprit searches,
//! reverts and regression tickets.
//!
//! Assumptions: none yet. The contract stub does nothing with any event.

use crate::events::{Effects, Event, Part};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

/// The tip part.
#[derive(Debug, Default)]
pub struct Tip {}

impl Tip {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        Tip {}
    }
}

impl Part for Tip {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
