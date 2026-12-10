//! The simulator's `world` part: machines, the load from outside Ignite, the progress of each
//! running command's CPU work, and the driver of the daemon's core scheduler (`sched::Ledger`),
//! which decides when a command gets its cores.
//!
//! This module also holds [`CommandSpec`], the description of a command that every part which
//! starts work hands to the world.
//!
//! Assumptions: none yet. The contract stub starts nothing and finishes nothing.

use ignite_core::protocol::Class;
use ignite_daemon::sched::Urgency;
use serde::Serialize;

use crate::events::{CommandId, Effects, Event, MachineId, Part, SessionId, TicketId, TreeId};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::State;
use crate::time::SimTime;

/// What a command does, as the daemon's records name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Test,
    Check,
    Land,
    Build,
    Run,
    Tip,
    Search,
    Explore,
    Other,
}

/// A command to run on a machine.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CommandSpec {
    pub id: CommandId,
    pub machine: MachineId,
    /// The class it asks for cores in, as the daemon's classes.
    pub class: Class,
    /// Work served ahead of every class, as `sched::Urgency`.
    pub urgency: Option<Urgency>,
    pub verb: Verb,
    pub family: Option<String>,
    pub ticket: Option<TicketId>,
    pub session: Option<SessionId>,
    pub tree: Option<TreeId>,
    pub cores_asked: u32,
    /// CPU seconds of work on a machine of speed 1.0.
    pub cpu_s: f64,
    /// The most cores it can use at once.
    pub max_parallel: f64,
    /// A compile-only build that gives cores back as it runs out of parallel work.
    pub shrinks: bool,
    pub on_tip_reserve: bool,
    pub resources: Vec<String>,
}

/// A machine as the run sees it, after the scenario's `[fleet]` overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct SimMachine {
    pub id: MachineId,
    pub name: String,
    pub cores: u32,
    pub workers: u32,
    pub speed: f64,
}

/// The world part.
#[derive(Debug, Default)]
pub struct World {
    machines: Vec<SimMachine>,
}

impl World {
    pub fn new(_snapshot: &Snapshot, _scenario: &Scenario, _seed: u64) -> Self {
        World::default()
    }

    pub fn machines(&self) -> &[SimMachine] {
        &self.machines
    }

    /// Queues `spec` on its machine's scheduler. It finishes with [`Event::CommandDone`].
    pub fn start(
        &mut self,
        _now: SimTime,
        _spec: CommandSpec,
        _state: &mut State,
        _fx: &mut Effects,
    ) {
    }
}

impl Part for World {
    fn handle(&mut self, _now: SimTime, _ev: &Event, _state: &mut State, _fx: &mut Effects) {}
}
