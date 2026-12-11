//! The agents part on small fixtures, driven by a loop that plays the main loop's part for the
//! world, the agents and a stand-in gate. The stand-in answers each gate request as the gate
//! part's contract says: a gate takes its recorded commands' time on an idle machine (ten
//! minutes when it has none), each failing family is reported at an even share of that time,
//! `report = "first"` ends the gate at its first failure, and a passed `land` gate logs
//! `Landed` when it ends. Times in the tests are seconds after the fixture's start.

use std::collections::BTreeSet;

use super::*;
use crate::events::{CommitId, EventQueue, LogRow};
use crate::fixture::FixtureBuilder;
use crate::scenario::{ReadyFloor, Supply};
use crate::state::{GateFailure, GateReport, OpenRegression};
use crate::world::World;

/// The stand-in gate part.
struct FakeGate {
    /// Each ticket's defects and the family whose checks detect it.
    defects: Vec<(TicketId, DefectId, String)>,
    fixed: BTreeSet<DefectId>,
    requests: Vec<(SimTime, GateRequest)>,
    landings: Vec<(SimTime, TicketId)>,
    /// Tickets whose next passed `land` gate the freeze refuses: answered as frozen, once.
    frozen: BTreeSet<TicketId>,
}

impl FakeGate {
    fn handle(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        for (at, ticket) in std::mem::take(&mut self.landings) {
            if at <= now {
                fx.log(
                    at,
                    Logged::Landed {
                        ticket,
                        commit: CommitId(0),
                    },
                );
            } else {
                self.landings.push((at, ticket));
            }
        }
        for request in std::mem::take(&mut state.gate_requests) {
            self.fixed.extend(request.fixed.iter().copied());
            let mut families: Vec<(String, Vec<DefectId>)> = Vec::new();
            for (t, d, family) in &self.defects {
                if *t != request.ticket || self.fixed.contains(d) {
                    continue;
                }
                match families.iter_mut().find(|(f, _)| f == family) {
                    Some((_, list)) => list.push(*d),
                    None => families.push((family.clone(), vec![*d])),
                }
            }
            let length: f64 = request
                .recorded
                .iter()
                .map(|c| c.cpu_s / c.max_parallel)
                .sum();
            let length = if request.recorded.is_empty() {
                600.0
            } else {
                length
            };
            let n = families.len() as f64;
            let first = state.scenario.land.report == Report::First;
            let failures: Vec<GateFailure> = families
                .into_iter()
                .enumerate()
                .take(if first { 1 } else { usize::MAX })
                .map(|(i, (family, defects))| GateFailure {
                    family,
                    at: now + Span::from_secs_f64(length * (i as f64 + 1.0) / (n + 1.0)),
                    defects,
                })
                .collect();
            let ended = match failures.first() {
                Some(f) if first => f.at,
                _ => now + Span::from_secs_f64(length),
            };
            for f in &failures {
                fx.schedule(f.at, Event::AgentWake(request.session));
            }
            fx.schedule(ended, Event::AgentWake(request.session));
            let frozen = failures.is_empty() && request.land && self.frozen.remove(&request.ticket);
            if failures.is_empty() && request.land && !frozen {
                self.landings.push((ended, request.ticket));
            }
            state.gate_reports.insert(
                request.session,
                GateReport {
                    attempt: request.attempt,
                    failures,
                    ended: Some(ended),
                    frozen,
                },
            );
            self.requests.push((now, request));
        }
    }
}

struct Harness {
    world: World,
    agents: Agents,
    gate: FakeGate,
    state: State,
    queue: EventQueue,
    log: Vec<LogRow>,
    t0: SimTime,
    names: Vec<String>,
}

impl Harness {
    fn new(snapshot: &Snapshot, scenario: Scenario, defects: &[(&str, u32, &str)]) -> Self {
        let names: Vec<String> = snapshot.tickets.iter().map(|t| t.id.clone()).collect();
        let index = |name: &str| TicketId(names.iter().position(|n| n == name).unwrap() as u32);
        let t0 = SimTime::from_timestamp(snapshot.meta.warmup_from);
        let mut queue = EventQueue::new();
        queue.push(t0, Event::UpkeepPass);
        Harness {
            world: World::new(snapshot, &scenario, 1),
            agents: Agents::new(snapshot, &scenario, 1),
            gate: FakeGate {
                defects: defects
                    .iter()
                    .map(|(t, d, f)| (index(t), DefectId(*d), (*f).to_owned()))
                    .collect(),
                fixed: BTreeSet::new(),
                requests: Vec::new(),
                landings: Vec::new(),
                frozen: BTreeSet::new(),
            },
            state: State::new(scenario),
            queue,
            log: Vec::new(),
            t0,
            names,
        }
    }

    fn ticket(&self, name: &str) -> TicketId {
        TicketId(self.names.iter().position(|n| n == name).unwrap() as u32)
    }

    fn secs(&self, at: SimTime) -> f64 {
        at.secs_since(self.t0)
    }

    fn run(&mut self, seconds: f64) {
        let end = self.t0 + Span::from_secs_f64(seconds);
        while self.queue.peek_time().is_some_and(|t| t <= end) {
            let (now, event) = self.queue.pop().expect("peeked");
            let mut fx = Effects::default();
            self.world.handle(now, &event, &mut self.state, &mut fx);
            self.agents.handle(now, &event, &mut self.state, &mut fx);
            self.gate.handle(now, &mut self.state, &mut fx);
            while !fx.start.is_empty() {
                for spec in std::mem::take(&mut fx.start) {
                    self.world.start(now, spec, &mut self.state, &mut fx);
                }
            }
            for (at, next) in fx.at {
                self.queue.push(at.max(now), next);
            }
            self.log.extend(fx.log);
        }
    }

    fn landed(&self, name: &str) -> Option<f64> {
        let ticket = self.ticket(name);
        self.log.iter().find_map(|row| match row.what {
            Logged::Landed { ticket: t, .. } if t == ticket => Some(self.secs(row.at)),
            _ => None,
        })
    }

    /// Each finished command of `name`'s claims: its verb, family, start and end.
    fn commands(&self, name: &str) -> Vec<(Verb, Option<String>, f64, f64)> {
        let ticket = self.ticket(name);
        self.log
            .iter()
            .filter_map(|row| match &row.what {
                Logged::CommandFinished { spec, started, .. } if spec.ticket == Some(ticket) => {
                    Some((
                        spec.verb,
                        spec.family.clone(),
                        self.secs(*started),
                        self.secs(row.at),
                    ))
                }
                _ => None,
            })
            .collect()
    }

    /// The moments `name`'s gates were asked for, with the defects each said were fixed.
    fn gates(&self, name: &str) -> Vec<(f64, Vec<u32>)> {
        let ticket = self.ticket(name);
        self.gate
            .requests
            .iter()
            .filter(|(_, r)| r.ticket == ticket)
            .map(|(at, r)| (self.secs(*at), r.fixed.iter().map(|d| d.0).collect()))
            .collect()
    }

    fn claimed(&self) -> Vec<TicketId> {
        self.log
            .iter()
            .filter_map(|row| match row.what {
                Logged::Claimed { ticket, .. } => Some(ticket),
                _ => None,
            })
            .collect()
    }
}

fn historical() -> Scenario {
    let mut scenario = Scenario::default();
    scenario.sim.supply = Supply::Historical;
    scenario
}

/// Ticket `A`, on a 32-core `m1` (so the ledger grants each command its cores at once): claimed at
/// 0, a test from 360 s to 660 s using two cores, then a `land`
/// gate at 1800 s whose commands take 600 s on two cores.
fn one_ticket() -> FixtureBuilder {
    FixtureBuilder::new()
        .machine("m1", 32, 1)
        .ticket("A", true, &["core"])
        .claim("A", "s1", "m1", (0.0, 1.0), "landed")
        .command("m1", "A", "s1", "test", "agent", None, 0.1, (300.0, 600.0))
        .command("m1", "A", "s1", "land", "land", None, 0.5, (600.0, 1200.0))
}

/// A closed ticket `L` whose claim holds one recorded fix loop: a `check` gate that failed in
/// family `f` at 360 s (60 s), then 120 s of thought, a `fix` test of 120 s and 60 s more
/// before its next gate. The loop is 300 s long.
fn with_loop(fixture: FixtureBuilder, first_command: i64) -> FixtureBuilder {
    let mut fixture = fixture
        .ticket("L", true, &["core"])
        .claim("L", "sl", "m1", (0.0, 1.0), "landed")
        .command("m1", "L", "sl", "check", "land", None, 0.1, (60.0, 60.0))
        .command(
            "m1",
            "L",
            "sl",
            "test",
            "agent",
            Some("fix"),
            0.15,
            (120.0, 120.0),
        )
        .command("m1", "L", "sl", "land", "land", None, 0.2, (60.0, 60.0))
        .check("c1", "f", 1.0)
        .defect(first_command, "c1", false, None);
    let closed = fixture.at(0.0);
    let row = fixture
        .snapshot_mut()
        .tickets
        .iter_mut()
        .find(|t| t.id == "L")
        .unwrap();
    row.closed = Some(closed);
    row.commits = vec!["abc".to_owned()];
    fixture
}

#[test]
fn a_recorded_ticket_replays_its_commands_and_lands_at_its_recorded_time() {
    let snapshot = one_ticket().build();
    let mut h = Harness::new(&snapshot, historical(), &[]);
    h.run(4.0 * 3600.0);
    // The test starts after 360 s of thought and runs its recorded 300 s.
    assert_eq!(h.commands("A"), vec![(Verb::Test, None, 360.0, 660.0)]);
    // The gate is asked for at 1800 s, as recorded, and takes 600 s: the recorded landing.
    assert_eq!(h.gates("A"), vec![(1800.0, vec![])]);
    assert_eq!(h.landed("A"), Some(2400.0));
    let a = h.ticket("A");
    assert_eq!(h.state.tickets[&a].status, TicketStatus::Landed);
}

#[test]
fn a_gate_that_no_longer_fails_drops_its_fix_loop() {
    // `A`'s `check` gate failed in `f` in history; nothing fails now.
    let snapshot = FixtureBuilder::new()
        .machine("m1", 32, 1)
        .ticket("A", true, &["core"])
        .claim("A", "s1", "m1", (0.0, 1.0), "landed")
        .command("m1", "A", "s1", "check", "land", None, 0.1, (60.0, 60.0))
        .command(
            "m1",
            "A",
            "s1",
            "test",
            "agent",
            Some("fix"),
            0.15,
            (120.0, 120.0),
        )
        .command("m1", "A", "s1", "land", "land", None, 0.2, (60.0, 60.0))
        .check("c1", "f", 1.0)
        .defect(1, "c1", false, None)
        .build();
    let mut h = Harness::new(&snapshot, historical(), &[]);
    h.run(4.0 * 3600.0);
    // The check gate at 360 s passes at 420 s, the loop is dropped, and the land gate is asked
    // for at once and lands 60 s later.
    assert_eq!(h.gates("A"), vec![(360.0, vec![]), (420.0, vec![])]);
    assert!(h.commands("A").iter().all(|c| c.1.is_none()));
    assert_eq!(h.landed("A"), Some(480.0));
}

#[test]
fn a_newly_detected_defect_inserts_a_loop_from_the_library() {
    let snapshot = with_loop(one_ticket(), 3).build();
    let mut h = Harness::new(&snapshot, historical(), &[("A", 7, "f")]);
    h.run(4.0 * 3600.0);
    // The land gate at 1800 s fails at 2100 s, half its 600 s. The library's one loop follows:
    // 120 s of thought, the `fix` test, 60 s more; then the same gate again, which passes.
    let fix = h.commands("A").into_iter().find(|c| c.1.is_some()).unwrap();
    assert_eq!((fix.2, fix.3), (2400.0 + 120.0 - 300.0, 2400.0 - 60.0));
    assert_eq!(h.gates("A"), vec![(1800.0, vec![]), (2400.0, vec![7])]);
    assert_eq!(h.landed("A"), Some(3000.0));
}

fn two_family_run(report: Report) -> Harness {
    let snapshot = with_loop(one_ticket(), 3).build();
    let mut scenario = historical();
    scenario.land.report = report;
    let mut h = Harness::new(&snapshot, scenario, &[("A", 7, "f"), ("A", 8, "g")]);
    h.run(6.0 * 3600.0);
    h
}

#[test]
fn first_costs_a_gate_and_loop_per_family_and_all_one_longer_loop() {
    // `first`: the gate at 1800 s stops at its first failure (a third of its 600 s), a 300 s
    // loop, the gate again at 2300 s finds only `g` (half its time in), another loop, and the
    // third gate lands.
    let first = two_family_run(Report::First);
    assert_eq!(
        first.gates("A"),
        vec![(1800.0, vec![]), (2300.0, vec![7]), (2900.0, vec![8])]
    );
    assert_eq!(
        first.commands("A").iter().filter(|c| c.1.is_some()).count(),
        2
    );
    assert_eq!(first.landed("A"), Some(3500.0));

    // `all`: the gate runs its 600 s and reports both; one loop 1.25 times as long (375 s).
    let all = two_family_run(Report::All);
    assert_eq!(all.gates("A"), vec![(1800.0, vec![]), (2775.0, vec![7, 8])]);
    let fixes: Vec<_> = all
        .commands("A")
        .into_iter()
        .filter(|c| c.1.is_some())
        .collect();
    assert_eq!(fixes.len(), 1);
    // 150 s of thought, then the `fix` test, 150 s long.
    assert_eq!((fixes[0].2, fixes[0].3), (2550.0, 2700.0));
    assert_eq!(all.landed("A"), Some(3375.0));
}

#[test]
fn stream_starts_the_loop_at_the_first_failure() {
    let h = two_family_run(Report::Stream);
    // `f` is reported 200 s into the gate, and the loop starts then: its test begins after
    // 120 s of thought, before the gate's end at 2400 s.
    let fix = h.commands("A").into_iter().find(|c| c.1.is_some()).unwrap();
    assert_eq!((fix.2, fix.3), (2120.0, 2240.0));
    // `g`, reported at 2200 s, joins the loop, which ends at 2300 s and is lengthened by a
    // quarter of 300 s; the next gate fixes both and lands.
    assert_eq!(h.gates("A"), vec![(1800.0, vec![]), (2375.0, vec![7, 8])]);
    assert_eq!(h.landed("A"), Some(2975.0));
}

#[test]
fn saturated_supply_keeps_the_ready_product_tickets_at_the_floor() {
    let snapshot = one_ticket().build();
    let mut scenario = Scenario::default();
    scenario.sim.ready_floor = ReadyFloor::Count(3);
    let mut h = Harness::new(&snapshot, scenario, &[]);
    h.run(1.0);
    let ready = |h: &Harness| {
        h.state
            .tickets
            .values()
            .filter(|t| t.product && t.status == TicketStatus::Ready)
            .count()
    };
    // `A` and two copies of it were ready; one went to the machine's one worker, and a third
    // copy took its place.
    assert_eq!(h.claimed().len(), 1);
    assert_eq!(ready(&h), 3);
    assert_eq!(h.state.copies.len(), 3);
    // Each landing is replaced: the floor holds after several claims.
    h.run(5.0 * 3600.0);
    assert!(h.claimed().len() > 2);
    assert_eq!(ready(&h), 3);
}

#[test]
fn a_regression_ticket_is_offered_before_product_tickets() {
    let snapshot = FixtureBuilder::new()
        .machine("m1", 32, 1)
        .ticket("P", true, &["core"])
        .ticket("R", false, &["core"])
        .claim("P", "s1", "m1", (0.0, 1.0), "landed")
        .claim("R", "s2", "m1", (1.0, 2.0), "landed")
        .check("c1", "f", 1.0)
        .regression("c1", "R", "bad", "good", 0.0)
        .build();
    let mut h = Harness::new(&snapshot, historical(), &[]);
    h.run(10.0);
    assert_eq!(h.claimed(), vec![h.ticket("R")]);

    // A regression the run files for the same check replays the recorded repair.
    let filed = h.state.file_ticket(
        "reg".to_owned(),
        false,
        0,
        crate::events::FiledKind::Regression,
    );
    h.state.regressions.push(OpenRegression {
        check: "c1".to_owned(),
        ticket: filed,
        culprit: None,
        filed: h.t0,
        deferred: false,
    });
    h.queue
        .push(h.t0 + Span::seconds(20), Event::TicketReady(filed));
    h.run(30.0);
    assert_eq!(h.state.copies.get(&filed), Some(&h.ticket("R")));
}

#[test]
fn under_release_a_worker_whose_passed_landing_the_freeze_holds_releases_the_ticket() {
    let snapshot = one_ticket().build();
    let mut scenario = historical();
    scenario.upkeep.on_freeze = OnFreeze::Release;
    let mut h = Harness::new(&snapshot, scenario, &[]);
    let a = h.ticket("A");
    h.gate.frozen.insert(a);
    h.run(4.0 * 3600.0);
    // The land gate asked for at 1800 s passes at 2400 s, but the freeze refuses its landing:
    // the worker releases `A` with its work kept, and the next claim starts at that gate.
    let released: Vec<f64> = h
        .log
        .iter()
        .filter_map(|row| match row.what {
            Logged::Released {
                ticket,
                how: ClaimEnd::Released,
                ..
            } if ticket == a => Some(h.secs(row.at)),
            _ => None,
        })
        .collect();
    assert_eq!(released, vec![2400.0]);
    assert_eq!(h.claimed(), vec![a, a]);
    assert_eq!(h.gates("A"), vec![(1800.0, vec![]), (2400.0, vec![])]);
    assert_eq!(h.landed("A"), Some(3000.0));
}

#[test]
fn a_gate_recorded_as_several_family_rows_is_one_gate() {
    // A `check` gate at 0.1 h, then an `ignite land` gate recorded as one row per family
    // command: `a` and `b` listed at 0.5 h for 60 s, then `a`'s batch when they end. `b` failed.
    let after = 0.5 + 60.0 / 3600.0;
    let snapshot = FixtureBuilder::new()
        .machine("m1", 32, 1)
        .ticket("A", true, &["core"])
        .claim("A", "s1", "m1", (0.0, 1.0), "landed")
        .command(
            "m1",
            "A",
            "s1",
            "check",
            "land",
            Some("a"),
            0.1,
            (60.0, 60.0),
        )
        .command(
            "m1",
            "A",
            "s1",
            "land",
            "land",
            Some("a"),
            0.5,
            (60.0, 60.0),
        )
        .command(
            "m1",
            "A",
            "s1",
            "land",
            "land",
            Some("b"),
            0.5,
            (60.0, 60.0),
        )
        .command(
            "m1",
            "A",
            "s1",
            "land",
            "land",
            Some("a"),
            after,
            (30.0, 30.0),
        )
        .check("c1", "b", 1.0)
        .defect(3, "c1", false, None)
        .build();
    let failed = trace::failed_families(&snapshot);
    let cut = trace::cut(&snapshot.claims[0], &snapshot, &failed);
    let gates: Vec<(bool, usize, Vec<String>)> = cut
        .iter()
        .filter_map(|s| match s {
            Segment::Gate(g) => Some((g.land, g.commands.len(), g.failed.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        gates,
        vec![(false, 1, vec![]), (true, 3, vec!["b".to_owned()])]
    );
}
