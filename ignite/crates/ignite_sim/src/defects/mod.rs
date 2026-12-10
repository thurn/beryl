//! The simulator's `defects` part: latent defects that landings bring, the checks that detect them,
//! flaky failures and repairs.
//!
//! Assumptions: none yet. The contract stub does nothing with any event.

use crate::events::{Effects, Event, Part};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

use crate::events::DefectId;
/// The defects part.
#[derive(Debug, Default)]
pub struct Defects {}

impl Defects {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        Defects {}
    }

    /// Whether `check` fails on a commit carrying `defect`.
    pub fn detects(&self, _defect: DefectId, _check: &str) -> bool {
        false
    }
}

impl Part for Defects {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
