//! The world on one-machine fixtures, driven by a loop that plays the main loop's part for the
//! world alone. Each test names the ledger rule its finish times show; the times are worked out
//! by hand from `ignite_daemon::sched` and the machine's derived limits.

use ignite_core::protocol::Class;
use ignite_core::time::Timestamp;

use super::{CommandSpec, Verb, World};
use crate::events::{CommandId, Effects, Event, EventQueue, Logged, MachineId, Part};
use crate::fixture::FixtureBuilder;
use crate::scenario::{MachineOverride, MachineState, Scenario, TipCores};
use crate::snapshot::{MachineSpan, OutsideLoad, Snapshot};
use crate::state::State;
use crate::time::{SimTime, Span};

/// One finished command: when it started and ended, in seconds after the fixture's start, its
/// queue time and the CPU seconds it used.
#[derive(Clone, Debug, PartialEq)]
struct Finished {
    id: u64,
    started: f64,
    ended: f64,
    queued: f64,
    cpu: f64,
}

struct Harness {
    world: World,
    state: State,
    queue: EventQueue,
    t0: SimTime,
    /// Commands to start, by moment, in order.
    starts: Vec<(SimTime, CommandSpec)>,
    finished: Vec<Finished>,
    done: Vec<(u64, f64)>,
}

impl Harness {
    fn new(snapshot: &Snapshot, scenario: Scenario) -> Self {
        Harness {
            world: World::new(snapshot, &scenario, 1),
            state: State::new(scenario),
            queue: EventQueue::new(),
            t0: SimTime::from_timestamp(snapshot.meta.warmup_from),
            starts: Vec::new(),
            finished: Vec::new(),
            done: Vec::new(),
        }
    }

    fn at(&self, seconds: f64) -> SimTime {
        self.t0 + Span::from_secs_f64(seconds)
    }

    fn secs(&self, at: SimTime) -> f64 {
        at.secs_since(self.t0)
    }

    fn start(&mut self, seconds: f64, spec: CommandSpec) {
        let at = self.at(seconds);
        self.starts.push((at, spec));
    }

    /// Runs every start and event up to `seconds` after the start.
    fn run(&mut self, seconds: f64) {
        let end = self.at(seconds);
        self.starts.sort_by_key(|(at, _)| *at);
        let mut starts = std::mem::take(&mut self.starts).into_iter().peekable();
        loop {
            let next_event = self.queue.peek_time().filter(|&t| t <= end);
            let next_start = starts.peek().map(|(at, _)| *at).filter(|&t| t <= end);
            let mut fx = Effects::default();
            let start_first = match (next_start, next_event) {
                (None, None) => break,
                (Some(s), Some(e)) => s <= e,
                (start, _) => start.is_some(),
            };
            if start_first {
                let (now, spec) = starts.next().expect("peeked");
                self.world.start(now, spec, &mut self.state, &mut fx);
            } else {
                let (now, event) = self.queue.pop().expect("peeked");
                if let Event::CommandDone(id) = event {
                    self.done.push((id.0, self.secs(now)));
                }
                self.world.handle(now, &event, &mut self.state, &mut fx);
            }
            for (at, event) in fx.at {
                self.queue.push(at, event);
            }
            for row in fx.log {
                if let Logged::CommandFinished {
                    spec,
                    started,
                    queued_s,
                    cpu_s,
                } = row.what
                {
                    self.finished.push(Finished {
                        id: spec.id.0,
                        started: self.secs(started),
                        ended: self.secs(row.at),
                        queued: queued_s,
                        cpu: cpu_s,
                    });
                }
            }
        }
    }

    fn finished(&self, id: u64) -> &Finished {
        self.finished
            .iter()
            .find(|f| f.id == id)
            .unwrap_or_else(|| panic!("command {id} did not finish: {:?}", self.finished))
    }
}

fn spec(id: u64, class: Class, cores: u32, cpu_s: f64, max_parallel: f64) -> CommandSpec {
    CommandSpec {
        id: CommandId(id),
        machine: MachineId(0),
        class,
        urgency: None,
        verb: Verb::Test,
        family: None,
        ticket: None,
        session: None,
        tree: None,
        cores_asked: cores,
        cpu_s,
        max_parallel,
        shrinks: false,
        on_tip_reserve: false,
        resources: Vec::new(),
    }
}

/// A machine of `cores` physical and logical cores and speed 1.0.
fn machine(cores: u32) -> FixtureBuilder {
    FixtureBuilder::new().machine("m0", cores, 2)
}

/// A cloud machine, which keeps no express or tip reserve (`capacity::derive_for_cloud`), so
/// every core is shared and no agent borrows a reserve.
fn cloud(cores: u32) -> Snapshot {
    let mut fixture = machine(cores);
    fixture.snapshot_mut().machines[0].kind = "cloud".to_owned();
    fixture.build()
}

fn approx(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

/// "Each gets what it asked for before the next gets anything", and "one command takes at most
/// two thirds of the cores". A 4-core machine keeps 2 express and 2 tip cores, which
/// `Limits::from_cores` cuts to 1 so that one core stays shared; two thirds of one core is
/// still one. So the first `batch` command runs on 1 core for 8 s, and the second, which asked
/// for the same, waits for it and then runs for 8 s more.
#[test]
fn two_equal_commands_in_one_class_run_one_after_the_other() {
    let mut h = Harness::new(&machine(4).build(), Scenario::default());
    h.start(0.0, spec(1, Class::Batch, 4, 8.0, 4.0));
    h.start(0.0, spec(2, Class::Batch, 4, 8.0, 4.0));
    h.run(60.0);
    assert_eq!(
        h.finished,
        vec![
            Finished {
                id: 1,
                started: 0.0,
                ended: 8.0,
                queued: 0.0,
                cpu: 8.0
            },
            Finished {
                id: 2,
                started: 8.0,
                ended: 16.0,
                queued: 8.0,
                cpu: 8.0
            },
        ]
    );
    assert_eq!(h.done, vec![(1, 8.0), (2, 16.0)]);
}

/// "A request that would start short of what it wants, while lower classes hold cores that
/// shrink, waits up to `RECLAIM_SECONDS` for them", and the shrinking grant gives back one
/// core on each step (`Ledger::shrink_below`). With no tip reserve a 12-core machine shares 10
/// cores, so the agent build gets two thirds of them, 6. A landing asking for 6 arrives at 2 s
/// with 4 free: it waits, and the build drops to 5 cores at once and to 4 at the next
/// once-a-second step, at 3 s. At 4 s the landing gets its 6 and runs 24 CPU seconds in 4 s.
/// The build did 12 + 5 + 4 = 21 of its 60 CPU seconds by 4 s and does the rest on 4 cores.
#[test]
fn a_landing_takes_cores_a_running_agent_build_gives_back() {
    let mut scenario = Scenario::default();
    scenario.tip.tip_build_cores = TipCores::Cores(0);
    let mut h = Harness::new(&machine(12).build(), scenario);
    let mut build = spec(1, Class::Agent, 8, 60.0, 8.0);
    build.verb = Verb::Build;
    build.shrinks = true;
    h.start(0.0, build);
    h.start(2.0, spec(2, Class::Land, 6, 24.0, 6.0));
    h.run(60.0);
    let land = h.finished(2);
    approx(land.started, 4.0);
    approx(land.ended, 8.0);
    approx(land.queued, 2.0);
    let build = h.finished(1);
    approx(build.started, 0.0);
    approx(build.ended, 13.75);
    approx(build.cpu, 60.0);
}

/// "A request with `Reserve::TipBuild` takes up to all of the reserve that no other such grant
/// holds and starts at once, whatever the shared cores". An 18-core machine with 6 tip cores
/// and 3 express cores shares 9 (jarvis in docs/ignite.md, "Derived capacity"), and two agent
/// commands hold all 9. A tip build asking for 6 at 1 s starts at once on the reserve and runs
/// 36 CPU seconds in 6 s, while the agents run undisturbed for 10 s.
#[test]
fn a_tip_build_starts_at_once_on_the_tip_reserve() {
    let mut scenario = Scenario::default();
    scenario.tip.tip_build_cores = TipCores::Cores(6);
    let mut h = Harness::new(&machine(18).build(), scenario);
    h.start(0.0, spec(1, Class::Agent, 6, 60.0, 6.0));
    h.start(0.0, spec(2, Class::Agent, 3, 30.0, 3.0));
    let mut tip = spec(3, Class::Tip, 6, 36.0, 6.0);
    tip.verb = Verb::Build;
    tip.on_tip_reserve = true;
    h.start(1.0, tip);
    h.run(60.0);
    let tip = h.finished(3);
    approx(tip.started, 1.0);
    approx(tip.ended, 7.0);
    approx(tip.queued, 0.0);
    for agent in [1, 2] {
        approx(h.finished(agent).ended, 10.0);
    }
}

/// "`idle` work ... is the first thing stopped when a higher class waits for cores". On a
/// 12-core cloud machine `idle` work may take cores up to 70% busy, 8, and takes them. At 10 s
/// one agent command gets the 4 free cores, and a second finds none: the idle command is
/// stopped there, with 80 CPU seconds used, and the second agent command starts on its cores in
/// the same moment.
#[test]
fn idle_work_is_stopped_when_agent_work_waits() {
    let mut h = Harness::new(&cloud(12), Scenario::default());
    let mut idle = spec(1, Class::Idle, 8, 800.0, 8.0);
    idle.verb = Verb::Explore;
    h.start(0.0, idle);
    h.start(10.0, spec(2, Class::Agent, 8, 80.0, 8.0));
    h.start(10.0, spec(3, Class::Agent, 2, 20.0, 2.0));
    h.run(120.0);
    let idle = h.finished(1);
    approx(idle.ended, 10.0);
    approx(idle.cpu, 80.0);
    let first = h.finished(2);
    approx(first.started, 10.0);
    approx(first.ended, 30.0);
    let second = h.finished(3);
    approx(second.started, 10.0);
    approx(second.ended, 20.0);
    assert!(h.done.contains(&(1, 10.0)), "{:?}", h.done);
}

/// "A build that only compiles gives a core back on each step to a waiting request of its own
/// class, but only to a small one" (`Ledger::shrink_to_share`). On a 12-core cloud machine an
/// agent build takes 8 cores and a test run the other 4. A one-core request at 2 s finds none:
/// the build's share with three commands is 12 / 3 = 4, so it gives one core back, and at the
/// next step, 3 s, the small request starts on it. The build did 16 + 7 CPU seconds by 3 s and
/// finishes its last 70 on 7 cores at 13 s.
#[test]
fn a_shrinking_build_gives_a_core_to_a_small_waiting_request() {
    let mut h = Harness::new(&cloud(12), Scenario::default());
    let mut build = spec(1, Class::Agent, 8, 93.0, 8.0);
    build.verb = Verb::Build;
    build.shrinks = true;
    h.start(0.0, build);
    h.start(0.0, spec(2, Class::Agent, 4, 24.0, 4.0));
    h.start(2.0, spec(3, Class::Agent, 1, 5.0, 1.0));
    h.run(60.0);
    let small = h.finished(3);
    approx(small.started, 3.0);
    approx(small.ended, 8.0);
    approx(h.finished(2).ended, 6.0);
    approx(h.finished(1).ended, 13.0);
}

/// "CPU busy beyond what Ignite uses belongs to processes outside Ignite and is not granted."
/// With 2 cores busy outside Ignite on a 12-core cloud machine, an agent command takes 8 and a
/// second, asking for 4, gets the 2 left and takes 4 s for 8 CPU seconds instead of 2 s.
#[test]
fn outside_load_lowers_grants() {
    let mut fixture = machine(12);
    let at = fixture.at(0.0);
    let snapshot = fixture.snapshot_mut();
    snapshot.machines[0].kind = "cloud".to_owned();
    snapshot.outside_load.push(outside("m0", at, 2.0));
    let mut h = Harness::new(&fixture.build(), Scenario::default());
    h.start(0.0, spec(1, Class::Agent, 8, 80.0, 8.0));
    h.start(0.0, spec(2, Class::Agent, 4, 8.0, 4.0));
    h.run(60.0);
    approx(h.finished(1).ended, 10.0);
    let second = h.finished(2);
    approx(second.started, 0.0);
    approx(second.ended, 4.0);
}

/// An `off` machine starts nothing: a command asked of a machine the snapshot records as off
/// until 60 s waits and starts when it comes on, and one asked of a machine the scenario turns
/// off never starts.
#[test]
fn an_off_machine_starts_nothing() {
    let mut fixture = FixtureBuilder::new()
        .machine("m0", 12, 2)
        .machine("m1", 12, 2);
    let (began, ended) = (fixture.at(0.0), fixture.at(60.0 / 3600.0));
    fixture.snapshot_mut().machine_states.push(MachineSpan {
        machine: "m0".to_owned(),
        state: "off".to_owned(),
        began,
        ended: Some(ended),
    });
    let mut scenario = Scenario::default();
    scenario.fleet.machine.insert(
        "m1".to_owned(),
        MachineOverride {
            state: Some(MachineState::Off),
            ..MachineOverride::default()
        },
    );
    let mut h = Harness::new(&fixture.build(), scenario);
    h.start(0.0, spec(1, Class::Agent, 1, 10.0, 1.0));
    let mut other = spec(2, Class::Agent, 1, 10.0, 1.0);
    other.machine = MachineId(1);
    h.start(0.0, other);
    h.run(3600.0);
    let first = h.finished(1);
    approx(first.started, 60.0);
    approx(first.ended, 70.0);
    approx(first.queued, 60.0);
    assert_eq!(h.finished.len(), 1, "{:?}", h.finished);
    assert_eq!(h.done, vec![(1, 70.0)]);
    assert_eq!(
        h.world.machine_state(MachineId(1), h.at(10.0)),
        Some(MachineState::Off)
    );
}

/// A command already waiting when its machine goes off is not started by a grant freed while
/// it is off. A 12-core machine with the fixture's 6 tip cores shares 4, so two `batch`
/// commands of 2 cores (two thirds of 4, rounded down) fill it until 40 s, and a third waits.
/// The machine is off from 30 s to 100 s, so the third starts at 100 s, not 40 s.
#[test]
fn a_waiting_command_does_not_start_while_its_machine_is_off() {
    let mut fixture = machine(12);
    let (began, ended) = (fixture.at(30.0 / 3600.0), fixture.at(100.0 / 3600.0));
    fixture.snapshot_mut().machine_states.push(MachineSpan {
        machine: "m0".to_owned(),
        state: "off".to_owned(),
        began,
        ended: Some(ended),
    });
    let mut h = Harness::new(&fixture.build(), Scenario::default());
    h.start(0.0, spec(1, Class::Batch, 2, 80.0, 2.0));
    h.start(0.0, spec(2, Class::Batch, 2, 80.0, 2.0));
    h.start(0.0, spec(3, Class::Batch, 2, 20.0, 2.0));
    h.run(3600.0);
    approx(h.finished(1).ended, 40.0);
    approx(h.finished(2).ended, 40.0);
    let third = h.finished(3);
    approx(third.started, 100.0);
    approx(third.ended, 110.0);
    approx(third.queued, 100.0);
}

fn outside(machine: &str, at: Timestamp, cores: f64) -> OutsideLoad {
    OutsideLoad {
        machine: machine.to_owned(),
        at,
        outside_cores: cores,
        cpu_percent: 0.0,
        idle_workers: 0,
        working_workers: 0,
        ready_tickets: 0,
    }
}

/// "An emergency's ticket ... goes ahead of every class but tip builds" (`AgentPriority::place`
/// in the daemon). A 2-core cloud machine shares both cores, and two ordinary agent commands hold
/// them, one until 8 s and one until 12 s. At 1 s an ordinary agent command and then one of a
/// ticket labelled `justiciar` ask for a core. The justiciar's command, an emergency, takes the
/// core freed at 8 s, though it asked second; the ordinary one waits for 12 s.
#[test]
fn a_justiciar_tickets_agent_command_runs_ahead_of_ordinary_agent_work() {
    use crate::events::TicketId;
    use crate::state::{SimTicket, TicketStatus};
    let mut h = Harness::new(&cloud(2), Scenario::default());
    for (id, name) in [(0, "P"), (1, "J")] {
        h.state.tickets.insert(
            TicketId(id),
            SimTicket {
                id: TicketId(id),
                name: name.to_owned(),
                epic: None,
                product: id == 0,
                priority: 2,
                status: TicketStatus::Ready,
            },
        );
    }
    h.state.emergency_labelled.insert(TicketId(1));
    let with_ticket = |id: u64, ticket: u32| CommandSpec {
        ticket: Some(TicketId(ticket)),
        ..spec(id, Class::Agent, 1, 8.0, 1.0)
    };
    h.start(0.0, with_ticket(1, 0));
    h.start(
        0.0,
        CommandSpec {
            cpu_s: 12.0,
            ..with_ticket(4, 0)
        },
    );
    h.start(1.0, with_ticket(2, 0));
    h.start(1.0, with_ticket(3, 1));
    h.run(60.0);
    approx(h.finished(3).started, 8.0);
    approx(h.finished(2).started, 12.0);
}
