//! The simulator's `world` part: machines, the load from outside Ignite, the progress of each
//! running command's CPU work, and the driver of the daemon's core scheduler
//! (`ignite_daemon::sched::Ledger`), which decides when a command gets its cores.
//!
//! This module also holds [`CommandSpec`], the description of a command that every part which
//! starts work hands to the world.
//!
//! Each machine runs one `Ledger`, the daemon's own, built by `Limits::from_cores` (the
//! arithmetic of `Limits::for_machine`) from `ignite_core::capacity::derive`. Every rule about
//! who gets cores, when, how many and when they give them back is the ledger's; this module
//! only drives it the way `ignite_daemon::sched::Scheduler` does (see `machine.rs` for how) and
//! moves each command's CPU work forward at the rate its grant allows.
//!
//! Assumptions:
//!
//! - A running command advances at `min(granted cores, max_parallel) * machine speed` CPU
//!   seconds of work per second, and uses `min(granted cores, max_parallel)` cores. Rates change
//!   only at events, so every finish time is exact to the millisecond (rounded up).
//! - A machine's scheduled cores are its `physical_cores` and half of each further logical core
//!   (`sched::effective_cores`). A `[fleet]` `cores` override sets both counts to that number.
//!   Its reserves and floors are `capacity::derive`'s, with the tip reserve from `[tip]
//!   tip_build_cores` (the snapshot's recorded `tip_build_cores` when `derived`). A `cloud`
//!   machine keeps no express or tip reserve, as `capacity::derive_for_cloud` says. Cores,
//!   reserves and floors are fixed at the start of the run: a `[[change]]` of `cores` takes no
//!   effect, because the daemon too derives them only when it starts.
//! - No shared resource has a declared capacity: the snapshot records none, so each named
//!   resource has the ledger's default of one holder.
//! - No request carries a memory estimate and the world reports no free memory or swap: the
//!   snapshot has no memory series, so memory pressure never holds work back.
//! - No request has a cores file, so grants never grow; `shrinks` grants give cores back as the
//!   ledger says. A grant's new size takes effect at once (a jobserver follows the file within
//!   one compile job, which is seconds).
//! - A request on the tip reserve (`on_tip_reserve`) is a tip round's build check
//!   (`Reserve::TipBuild`) when its verb is `Build`, and one of the round's other commands
//!   (`Reserve::TipRound`) otherwise.
//! - An `agent` request of a ticket that has an open regression, or of the open master-lag
//!   justiciar ticket, carries that ticket as its queue priority, as the daemon's dispatch does.
//! - **Urgency.** A command whose part set no urgency (only the tip part sets one) takes it from
//!   its ticket when its class is `agent` or `land`: an emergency for an open ticket labelled
//!   `justiciar` or `incident` (or filed by the run as a justiciar, master-mover or recovery
//!   ticket), and for a ticket the emergency in force lets land (`State::ticket_urgency`), as
//!   `AgentPriority::place` in `ignite_daemon`'s `supervise::priority` does. That function reads
//!   the hub's mirror and the tree table, so the rule is followed here rather than called. A
//!   rush (`ignite rush`) is never modelled: the snapshot does not record which sessions were
//!   rushed.
//! - The ledger reads each grant's CPU use every `[world] sample_seconds` (default 5) while the
//!   machine has commands running, and not otherwise. The daemon reads every second, but its
//!   lending window is 30 s, so five-second readings lend at nearly the same moments for many
//!   fewer events.
//! - The scheduler steps whenever a request arrives or a grant ends, as the daemon's `advance`
//!   does, and once a second ([`ignite_daemon::sched::SAMPLE_EVERY`]) while a request waits,
//!   so a waiter's reclaim and aging deadlines and the one-core-per-step shrinking happen at
//!   the daemon's pace.
//! - Load from outside Ignite follows the snapshot's `outside_load` rows, each holding until the
//!   next row for its machine; before a machine's first row it is zero. It reaches the ledger as
//!   the machine's busy fraction, as the daemon's `Scheduler::sample` reports it, so the ledger
//!   subtracts it by its own rules.
//! - An `idle` command the ledger stops ends at once, with [`Event::CommandStopped`] (its CPU
//!   used so far) and then [`Event::CommandDone`]: the daemon's supervisor ends a stopped command within its grace, seconds.
//! - An `off` machine starts nothing: a command asked of it, or still waiting when it went off,
//!   waits outside the ledger until the machine is on again, and its queue time counts from
//!   when it was asked. Commands already running finish. A `checks-only` machine runs commands like an `active` one; that it takes
//!   no worker is the agents part's rule ([`World::machine_state`]). The state is the
//!   scenario's `[fleet]` override when set, else the snapshot's `machine_states` span, else
//!   `active`.
//! - A command asked of a machine the run does not have never starts.

mod machine;
#[cfg(test)]
mod tests;

use ignite_core::protocol::Class;
use ignite_daemon::sched::Urgency;
use serde::Serialize;

use crate::events::{CommandId, Effects, Event, MachineId, Part, SessionId, TicketId, TreeId};
use crate::scenario::{MachineState, Scenario};
use crate::snapshot::Snapshot;
use crate::state::{FleetMachine, State};
use crate::time::SimTime;

use machine::Node;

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
#[derive(Default)]
pub struct World {
    machines: Vec<SimMachine>,
    nodes: Vec<Node>,
    /// Whether each machine has been serviced once, which schedules its outside load and state
    /// changes. The world has no start hook, so the first event it sees does this.
    primed: bool,
}

impl World {
    pub fn new(snapshot: &Snapshot, scenario: &Scenario, _seed: u64) -> Self {
        let mut world = World::default();
        for (index, row) in snapshot.machines.iter().enumerate() {
            let id = MachineId(u32::try_from(index).unwrap_or(u32::MAX));
            let node = Node::new(id, row, snapshot, scenario);
            world.machines.push(node.machine().clone());
            world.nodes.push(node);
        }
        world
    }

    pub fn machines(&self) -> &[SimMachine] {
        &self.machines
    }

    /// Whether `machine` is `active`, `checks-only` or `off` at `now`.
    pub fn machine_state(&self, machine: MachineId, now: SimTime) -> Option<MachineState> {
        self.node(machine).map(|n| n.state_at(now))
    }

    /// Queues `spec` on its machine's scheduler. It finishes with [`Event::CommandDone`].
    pub fn start(&mut self, now: SimTime, spec: CommandSpec, state: &mut State, fx: &mut Effects) {
        self.prime(now, state, fx);
        let Some(index) = self.index(spec.machine) else {
            return;
        };
        let node = &mut self.nodes[index];
        node.ask(now, spec, state);
        node.service(now, state, fx);
    }

    fn prime(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        if self.primed {
            return;
        }
        self.primed = true;
        for node in &mut self.nodes {
            node.service(now, state, fx);
        }
    }

    fn index(&self, machine: MachineId) -> Option<usize> {
        let index = usize::try_from(machine.0).ok()?;
        (index < self.nodes.len()).then_some(index)
    }

    fn node(&self, machine: MachineId) -> Option<&Node> {
        self.index(machine).map(|i| &self.nodes[i])
    }
}

impl Part for World {
    fn handle(&mut self, now: SimTime, ev: &Event, state: &mut State, fx: &mut Effects) {
        self.prime(now, state, fx);
        match ev {
            Event::LoadSample(machine) => {
                if let Some(index) = self.index(*machine) {
                    self.nodes[index].woken(now);
                    self.nodes[index].service(now, state, fx);
                }
            }
            Event::UpkeepPass => {
                // Upkeep reads the machines through `State`, so refresh them before it runs.
                for (node, machine) in self.nodes.iter().zip(&self.machines) {
                    state.fleet.insert(
                        machine.id,
                        FleetMachine {
                            cores: machine.cores,
                            state: node.state_at(now),
                        },
                    );
                }
            }
            Event::ScenarioChange(_) => {
                for (node, machine) in self.nodes.iter_mut().zip(&mut self.machines) {
                    node.rescenario(now, &state.scenario);
                    *machine = node.machine().clone();
                    node.service(now, state, fx);
                }
            }
            _ => {}
        }
    }
}
