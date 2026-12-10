//! The simulator's `upkeep` part: the freeze, the master mover, the justiciar, emergencies and
//! exploration.
//!
//! Assumptions: none yet. The contract stub does nothing with any event.

use crate::events::{Effects, Event, Part};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

/// The upkeep part.
#[derive(Debug, Default)]
pub struct Upkeep {}

impl Upkeep {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        Upkeep {}
    }
}

impl Part for Upkeep {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
