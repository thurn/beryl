//! Upkeep's behavior on small hand-built states, driven by a loop that plays the world's part:
//! it delivers events in order and finishes each exploration command after its own length.

use ignite_daemon::sched::Urgency;

use super::*;
use crate::events::{EventQueue, LogRow, MachineId, Stage};
use crate::fixture::FixtureBuilder;
use crate::scenario::{Limit, Never, YieldRate};
use crate::state::{Landing, OpenRegression, SimCommit, SimTicket};

struct Harness {
    up: Upkeep,
    state: State,
    queue: EventQueue,
    log: Vec<LogRow>,
    started: Vec<crate::world::CommandSpec>,
}

fn t0() -> SimTime {
    SimTime::from_timestamp(FixtureBuilder::new().at(0.0))
}

fn hours(h: f64) -> Span {
    Span::from_secs_f64(h * 3600.0)
}

fn ticket(state: &mut State, id: u32) -> TicketId {
    let id = TicketId(id);
    state.tickets.insert(
        id,
        SimTicket {
            id,
            name: format!("t{}", id.0),
            epic: None,
            product: true,
            priority: 2,
            status: TicketStatus::Ready,
        },
    );
    id
}

fn commit(state: &mut State, at: SimTime, defects: &[u32]) {
    let n = state.staging.len() as u32;
    state.staging.push(SimCommit {
        id: CommitId(n),
        landing: Landing::Ticket {
            ticket: TicketId(0),
            replayed: false,
        },
        areas: Vec::new(),
        files: Vec::new(),
        defects: defects.iter().map(|d| DefectId(*d)).collect(),
        at,
    });
}

impl Harness {
    fn new(setup: impl FnOnce(&mut Scenario)) -> Self {
        let snapshot = FixtureBuilder::new().machine("m0", 4, 2).build();
        let mut scenario = Scenario::default();
        setup(&mut scenario);
        let mut state = State::new(scenario.clone());
        // The world's view of the machine, which it refreshes before each pass.
        state.fleet.insert(
            MachineId(0),
            crate::state::FleetMachine {
                cores: 4,
                state: crate::scenario::MachineState::Active,
            },
        );
        let mut queue = EventQueue::new();
        queue.push(t0(), Event::UpkeepPass);
        Harness {
            up: Upkeep::new(&snapshot, &scenario, 1),
            state,
            queue,
            log: Vec::new(),
            started: Vec::new(),
        }
    }

    /// Handles every event up to and including `at`.
    fn step_to(&mut self, at: SimTime) {
        while self.queue.peek_time().is_some_and(|t| t <= at) {
            let (now, ev) = self.queue.pop().unwrap();
            let mut fx = Effects::default();
            self.up.handle(now, &ev, &mut self.state, &mut fx);
            for spec in fx.start {
                let wall = Span::from_secs_f64(spec.cpu_s / spec.max_parallel);
                self.queue.push(now + wall, Event::CommandDone(spec.id));
                self.started.push(spec);
            }
            for (when, next) in fx.at {
                self.queue.push(when, next);
            }
            self.log.extend(fx.log);
        }
    }

    fn rows(&self, f: impl Fn(&Logged) -> bool) -> Vec<SimTime> {
        self.log
            .iter()
            .filter(|r| f(&r.what))
            .map(|r| r.at)
            .collect()
    }
}

#[test]
fn freezes_at_exactly_six_hours_and_refuses_ordinary_landings() {
    let mut h = Harness::new(|_| {});
    let ordinary = ticket(&mut h.state, 0);
    let fix = ticket(&mut h.state, 1);
    h.state.regressions.push(OpenRegression {
        check: "c".to_owned(),
        ticket: fix,
        culprit: None,
        filed: t0(),
        deferred: false,
    });
    commit(&mut h.state, t0(), &[]);

    h.step_to(t0() + Span(hours(6.0).0 - 60_000));
    assert!(!h.state.frozen && h.state.landing_allowed(ordinary));
    assert!(h.rows(|w| matches!(w, Logged::FreezeStarted)).is_empty());

    h.step_to(t0() + hours(6.0));
    assert_eq!(
        h.rows(|w| matches!(w, Logged::FreezeStarted)),
        vec![t0() + hours(6.0)]
    );
    assert!(h.state.frozen);
    assert!(!h.state.landing_allowed(ordinary));
    assert!(h.state.landing_allowed(fix));
    // The recovery ticket, the justiciar ticket (filed at two hours) and the postmortem (six
    // hours) may land.
    let kinds: Vec<_> = h.state.filed.iter().map(|(t, k)| (*t, *k)).collect();
    assert_eq!(kinds.len(), 3);
    for (t, k) in kinds {
        assert!(h.state.landing_allowed(t), "{k:?}");
    }
    let recovery = h.state.emergency.as_ref().unwrap().ticket.unwrap();
    assert_eq!(h.state.tickets[&recovery].priority, 0);
    assert_eq!(h.state.filed[&recovery], FiledKind::Emergency);
}

#[test]
fn the_freeze_ends_when_master_catches_up() {
    let mut h = Harness::new(|_| {});
    commit(&mut h.state, t0(), &[]);
    h.step_to(t0() + hours(6.0));
    // A landing made during the freeze is not one `master` must reach.
    commit(&mut h.state, t0() + hours(6.5), &[]);
    h.step_to(t0() + hours(7.0));
    assert!(h.state.frozen);
    h.state.master = Some(CommitId(0));
    h.step_to(t0() + hours(8.0));
    assert_eq!(
        h.rows(|w| matches!(w, Logged::FreezeEnded)),
        vec![t0() + hours(7.0) + Span::seconds(60)]
    );
    assert!(!h.state.frozen && h.state.emergency.is_none());
    let recovery = h
        .state
        .filed
        .iter()
        .find(|(_, k)| **k == FiledKind::Emergency)
        .map(|(t, _)| *t)
        .unwrap();
    assert!(!h.state.is_open(recovery));
}

#[test]
fn off_never_freezes() {
    let mut h = Harness::new(|s| s.upkeep.freeze_after_hours = Limit::Off(Never::Off));
    commit(&mut h.state, t0(), &[]);
    h.step_to(t0() + hours(30.0));
    assert!(!h.state.frozen);
    assert!(h.rows(|w| matches!(w, Logged::FreezeStarted)).is_empty());
}

#[test]
fn the_justiciar_marks_tip_work_urgent() {
    let mut h = Harness::new(|_| {});
    commit(&mut h.state, t0(), &[]);
    h.step_to(t0() + Span(hours(2.0).0 - 60_000));
    assert_eq!(h.state.tip_urgency(), None);
    h.step_to(t0() + hours(2.0));
    assert_eq!(h.state.tip_urgency(), Some(Urgency::Emergency));
    assert_eq!(
        h.rows(|w| matches!(
            w,
            Logged::TicketFiled {
                kind: FiledKind::Justiciar,
                ..
            }
        )),
        vec![t0() + hours(2.0)]
    );
    // Once `master` moves and nobody holds the ticket, the urgency ends.
    h.state.master = Some(CommitId(0));
    h.step_to(t0() + hours(2.0) + Span::seconds(60));
    assert_eq!(h.state.tip_urgency(), None);
}

#[test]
fn the_master_mover_fixes_the_oldest_holding_defect_when_it_lands() {
    let mut h = Harness::new(|s| s.upkeep.master_mover_after_minutes = Limit::Value(30.0));
    commit(&mut h.state, t0(), &[5]);
    commit(&mut h.state, t0() + Span::minutes(10), &[7]);
    h.step_to(t0() + Span::seconds(29 * 60));
    assert!(h.state.filed.is_empty());
    h.step_to(t0() + Span::minutes(30));
    assert_eq!(
        h.rows(|w| matches!(w, Logged::TicketFiled { .. })),
        vec![t0() + Span::minutes(30)]
    );
    let mover = *h.state.filed.keys().next().unwrap();
    assert_eq!(h.state.tickets[&mover].priority, 0);
    h.step_to(t0() + Span::minutes(40));
    assert!(h.state.fixed_defects.is_empty());
    h.state.tickets.get_mut(&mover).unwrap().status = TicketStatus::Landed;
    h.step_to(t0() + Span::minutes(41));
    assert_eq!(
        h.state.fixed_defects.iter().copied().collect::<Vec<_>>(),
        vec![DefectId(5)]
    );
    assert_eq!(
        h.rows(|w| matches!(
            w,
            Logged::DefectFixed {
                defect: DefectId(5)
            }
        )),
        vec![t0() + Span::minutes(41)]
    );
}

fn exploring(yield_rate: f64) -> Harness {
    let mut h = Harness::new(|s| s.explore.yield_per_cpu_hour = YieldRate::Value(yield_rate));
    // Master is current, so nothing but exploration acts.
    commit(&mut h.state, t0(), &[9]);
    h.state.master = Some(CommitId(0));
    h
}

#[test]
fn exploration_with_yield_zero_finds_nothing() {
    let mut h = exploring(0.0);
    h.step_to(t0() + hours(2.0));
    assert!(!h.started.is_empty());
    assert!(
        h.rows(|w| matches!(w, Logged::DefectDetected { .. }))
            .is_empty()
    );
    // Four cores under a 70% cap is two whole cores, the first pass and every one after.
    assert_eq!(h.started[0].cores_asked, 2);
    assert!(
        h.started
            .iter()
            .all(|s| s.verb == crate::world::Verb::Explore)
    );
}

#[test]
fn exploration_with_yield_one_finds_a_defect_within_the_first_cpu_hour() {
    let mut h = exploring(1.0);
    h.step_to(t0() + hours(1.0));
    assert_eq!(
        h.rows(|w| matches!(
            w,
            Logged::DefectDetected {
                defect: DefectId(9),
                stage: Stage::Explore
            }
        )),
        vec![t0() + Span::minutes(10)]
    );
    assert!(h.state.detected_defects.contains(&DefectId(9)));
    let first = h.log.iter().find_map(|r| match r.what {
        Logged::IdleCapacity {
            available_cores,
            explored_cores,
        } => Some((available_cores, explored_cores)),
        _ => None,
    });
    assert_eq!(first, Some((2.8, 2)));
}

#[test]
fn exploration_stays_under_the_busy_cap() {
    let mut h = exploring(1.0);
    h.state.busy_cores.insert(MachineId(0), 2.5);
    h.step_to(t0() + Span::minutes(5));
    assert!(h.started.is_empty());
}

fn justiciar_filings(h: &Harness) -> Vec<SimTime> {
    h.rows(|w| {
        matches!(
            w,
            Logged::TicketFiled {
                kind: FiledKind::Justiciar,
                ..
            }
        )
    })
}

#[test]
fn a_closed_justiciar_ticket_is_not_refiled_within_two_hours() {
    let mut h = Harness::new(|_| {});
    commit(&mut h.state, t0(), &[]);
    h.step_to(t0() + hours(2.0));
    let first = h.state.justiciar.unwrap();
    // A worker closes it half a minute later; the next pass notices.
    h.state.tickets.get_mut(&first).unwrap().status = TicketStatus::Closed;
    h.step_to(t0() + hours(4.0));
    assert_eq!(justiciar_filings(&h), vec![t0() + hours(2.0)]);
    assert!(h.state.justiciar.is_none());
    h.step_to(t0() + hours(4.0) + Span::seconds(60));
    assert_eq!(
        justiciar_filings(&h),
        vec![t0() + hours(2.0), t0() + hours(4.0) + Span::seconds(60)]
    );
}

#[test]
fn open_regressions_stand_in_for_the_justiciar_until_four_hours() {
    let mut h = Harness::new(|_| {});
    commit(&mut h.state, t0(), &[]);
    let r = h
        .state
        .file_ticket("r".to_owned(), false, 0, FiledKind::Regression);
    h.step_to(t0() + hours(3.0));
    assert!(justiciar_filings(&h).is_empty());
    h.step_to(t0() + hours(4.0));
    assert_eq!(justiciar_filings(&h), vec![t0() + hours(4.0)]);
    assert!(h.state.is_open(r));
}

#[test]
fn a_six_hour_stall_files_one_p1_postmortem_even_with_the_freeze_off() {
    let mut h = Harness::new(|s| s.upkeep.freeze_after_hours = Limit::Off(Never::Off));
    commit(&mut h.state, t0(), &[]);
    h.step_to(t0() + hours(10.0));
    let p1: Vec<_> = h
        .state
        .tickets
        .values()
        .filter(|t| t.priority == 1)
        .collect();
    assert_eq!(p1.len(), 1);
    assert_eq!(h.state.filed[&p1[0].id], FiledKind::Justiciar);
}

#[test]
fn the_mover_waits_for_the_lag_to_pass_its_threshold_again() {
    let mut h = Harness::new(|s| s.upkeep.master_mover_after_minutes = Limit::Value(30.0));
    commit(&mut h.state, t0(), &[1]);
    h.step_to(t0() + hours(1.0));
    let mover = |h: &Harness| {
        h.rows(|w| {
            matches!(
                w,
                Logged::TicketFiled {
                    kind: FiledKind::MasterMover,
                    ..
                }
            )
        })
        .len()
    };
    assert_eq!(mover(&h), 1);
    let id = *h
        .state
        .filed
        .iter()
        .find(|(_, k)| **k == FiledKind::MasterMover)
        .map(|(t, _)| t)
        .unwrap();
    h.state.tickets.get_mut(&id).unwrap().status = TicketStatus::Closed;
    h.step_to(t0() + hours(3.0));
    assert_eq!(mover(&h), 1, "the lag never fell below the threshold");
}

#[test]
fn a_closed_recovery_ticket_is_reopened_while_the_freeze_stands() {
    let mut h = Harness::new(|_| {});
    commit(&mut h.state, t0(), &[]);
    h.step_to(t0() + hours(6.0));
    let recovery = h.state.emergency.as_ref().unwrap().ticket.unwrap();
    h.state.tickets.get_mut(&recovery).unwrap().status = TicketStatus::Closed;
    h.step_to(t0() + hours(6.0) + Span::seconds(60));
    assert!(h.state.is_open(recovery));
}

#[test]
fn a_stopped_exploration_command_earns_only_the_cpu_it_used() {
    // Yield 0.5 per CPU-hour: a full 2-core, 10-minute slice is 1/3 CPU-hour, so its chance is
    // `1 - 0.5^(1/3)`, about 0.206, and a command stopped at once earns a chance of exactly 0.
    let mut h = exploring(0.5);
    h.step_to(t0());
    let spec = h.started[0].clone();
    h.up.handle(
        t0(),
        &Event::CommandStopped {
            id: spec.id,
            cpu_s: 0.0,
        },
        &mut h.state,
        &mut Effects::default(),
    );
    let mut fx = Effects::default();
    h.up.handle(t0(), &Event::CommandDone(spec.id), &mut h.state, &mut fx);
    assert!(fx.log.is_empty());
    assert!(h.state.detected_defects.is_empty());
}

#[test]
fn an_off_machine_gets_no_exploration() {
    let mut h = exploring(1.0);
    h.state.fleet.get_mut(&MachineId(0)).unwrap().state = crate::scenario::MachineState::Off;
    h.step_to(t0() + Span::minutes(30));
    assert!(h.started.is_empty());
}

#[test]
fn exploration_uses_the_overridden_cores() {
    let mut h = exploring(1.0);
    h.state.fleet.get_mut(&MachineId(0)).unwrap().cores = 10;
    h.step_to(t0());
    // 70% of 10 cores is 7.
    assert_eq!(h.started[0].cores_asked, 7);
}

#[test]
fn idle_cores_are_counted_before_exploration_fills_them() {
    let mut h = exploring(0.0);
    h.step_to(t0());
    // The world counts the 2 cores of the command just started as busy.
    h.state.busy_cores.insert(MachineId(0), 2.0);
    h.step_to(t0() + Span::minutes(2));
    let reported: Vec<f64> = h
        .log
        .iter()
        .filter_map(|r| match r.what {
            Logged::IdleCapacity {
                available_cores, ..
            } => Some(available_cores),
            _ => None,
        })
        .collect();
    // 70% of 4 cores, before and after exploration took 2 of them.
    assert!(reported.len() >= 2);
    assert!(
        reported.iter().all(|a| (*a - 2.8).abs() < 1e-9),
        "{reported:?}"
    );
}
