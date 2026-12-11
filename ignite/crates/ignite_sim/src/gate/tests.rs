//! The gate part on a one-machine rig: commands finish the moment they start, so each test reads
//! the plan, the commands and the log. Expected values are worked out by hand from
//! `ignite_core::score`: a check's chance of failing is `(failures + 20 * family_rate) /
//! (runs + 20)` and its score that chance over its cost in billions; the default budget is
//! 60 s at 17.5 billion a second, 1,050 billion, with a threshold of 2.85e-4.
#![allow(clippy::float_cmp)]

use std::collections::BTreeMap;

use ignite_core::manifest::InputPattern;
use ignite_core::score::{AreaRecord, Cost};

use super::costs::{FamilyCost, GateCosts, adjust};
use super::{Ctx, FamilyFacts, Gate, GateRequest, LandStep};
use crate::builds::Builds;
use crate::builds::cache::ResultCache;
use crate::builds::cost::BuildCosts;
use crate::builds::inputs::Inputs;
use crate::builds::trees::Trees;
use crate::defects::{Defect, Defects, Kind, Origin};
use crate::events::{
    CommitId, DefectId, Effects, Event, LogRow, Logged, MachineId, Part, SessionId, TicketId,
};
use crate::rng::Rng;
use crate::scenario::{LandMode, Report, Scenario, StagePlace, StageRule};
use crate::state::{CheckRecord, Landing, SimCommit, State};
use crate::time::SimTime;
use crate::world::{CommandSpec, Verb};

const T: TicketId = TicketId(0);

struct Rig {
    gate: Gate,
    builds: Builds,
    defects: Defects,
    state: State,
    now: SimTime,
    started: Vec<CommandSpec>,
    log: Vec<LogRow>,
    events: Vec<Event>,
}

/// A check of family `family` costing `billions`, with `runs` runs and `failures` failures after
/// changes to area `core`.
fn record(family: &str, billions: f64, runs: u32, failures: u32) -> CheckRecord {
    CheckRecord {
        family: family.to_owned(),
        cost: Cost::Billions(billions),
        areas: BTreeMap::from([("core".to_owned(), AreaRecord { runs, failures })]),
        on: true,
        protected: false,
    }
}

fn defect(id: u32, checks: &[&str]) -> Defect {
    Defect {
        id: DefectId(id),
        origin: Origin::Gate,
        landing: Some(T),
        kind: Kind::Product,
        family: "a".to_owned(),
        detectors: checks.iter().map(|c| ((*c).to_owned(), 0.0)).collect(),
        appears: None,
        fixed_by: None,
        copy_of: None,
        introduced: None,
        commit: None,
        detected: None,
        fixed: None,
        fixed_at: None,
        escaped: None,
    }
}

/// Families `a` (always, builds), `b` (builds nothing) and `c`, which all read `src`.
/// `a:x` costs 17, `b:one` and `b:two` 600 each and `c:cold` 100.
///
/// - `a:x`: no record.
/// - `b:one`, `b:two`: 10 runs, 10 failures, so a chance of 1 and a score of 1/600.
/// - `c:cold`: 1,000 runs and no failure, a chance of 0.
fn rig(defects: Vec<Defect>) -> Rig {
    let path = |p: &str| vec![InputPattern::Path(p.to_owned())];
    let inputs = Inputs {
        products: BTreeMap::new(),
        families: ["a", "b", "c"]
            .iter()
            .map(|f| ((*f).to_owned(), path("src")))
            .collect(),
    };
    let checks = [
        ("a:x", record("a", 17.0, 0, 0)),
        ("b:one", record("b", 600.0, 10, 10)),
        ("b:two", record("b", 600.0, 10, 10)),
        ("c:cold", record("c", 100.0, 1000, 0)),
    ];
    let mut state = State::new(Scenario::default());
    state.checks.insert(
        "a:x".into(),
        CheckRecord {
            areas: BTreeMap::new(),
            ..checks[0].1.clone()
        },
    );
    for (name, record) in &checks[1..] {
        state.checks.insert((*name).to_owned(), record.clone());
    }
    let cache = ResultCache::new(
        7,
        inputs,
        ["a", "b", "c"]
            .iter()
            .map(|f| ((*f).to_owned(), 1.0))
            .collect(),
        checks
            .iter()
            .map(|(n, r)| ((*n).to_owned(), r.family.clone()))
            .collect(),
    );
    let facts = BTreeMap::from([
        (
            "a".to_owned(),
            FamilyFacts {
                always: true,
                builds: true,
                needs: Vec::new(),
            },
        ),
        ("b".to_owned(), FamilyFacts::default()),
        ("c".to_owned(), FamilyFacts::default()),
    ]);
    let costs = GateCosts::with(
        &[(
            "a",
            FamilyCost {
                median_cpu_s: 9.0,
                min_cpu_s: 2.0,
                parallel: 2.0,
            },
        )],
        Some(FamilyCost {
            median_cpu_s: 30.0,
            min_cpu_s: 30.0,
            parallel: 4.0,
        }),
    );
    Rig {
        gate: Gate::with_parts(facts, costs, Rng::new(1)),
        builds: Builds::with_parts(
            Trees::new(&[2]),
            BuildCosts::default(),
            cache,
            vec!["fleet".to_owned()],
            true,
        ),
        defects: Defects::from_defects(defects, BTreeMap::new(), BTreeMap::new(), Rng::new(2)),
        state,
        now: SimTime(1_000),
        started: Vec::new(),
        log: Vec::new(),
        events: Vec::new(),
    }
}

fn request(files: &[&str]) -> GateRequest {
    let mut req = GateRequest::new(T, MachineId(0));
    req.session = Some(SessionId(3));
    req.areas = vec!["core".to_owned()];
    req.files = files.iter().map(|f| (*f).to_owned()).collect();
    req
}

impl Rig {
    /// Hands every command the effects start to the gate as done, and everything it then starts.
    fn settle(&mut self, fx: Effects) {
        let mut pending = vec![fx];
        while let Some(fx) = pending.pop() {
            self.log.extend(fx.log);
            self.events.extend(fx.at.into_iter().map(|(_, e)| e));
            for spec in fx.start {
                self.started.push(spec.clone());
                let mut next = Effects::default();
                self.gate.handle(
                    self.now,
                    &Event::CommandDone(spec.id),
                    &mut self.state,
                    &mut next,
                );
                pending.push(next);
            }
        }
    }

    fn gate(&mut self, req: &GateRequest) {
        let mut fx = Effects::default();
        let mut ctx = Ctx {
            builds: &mut self.builds,
            defects: &mut self.defects,
        };
        self.gate
            .gate(self.now, req.clone(), &mut ctx, &mut self.state, &mut fx);
        self.settle(fx);
    }

    fn land(&mut self, req: &GateRequest) -> LandStep {
        let mut fx = Effects::default();
        let mut ctx = Ctx {
            builds: &mut self.builds,
            defects: &mut self.defects,
        };
        let step = self
            .gate
            .land(self.now, req, &mut ctx, &mut self.state, &mut fx);
        self.settle(fx);
        step
    }

    fn ran(&self) -> Vec<String> {
        let out = self.gate.outcome(T).expect("the gate ended");
        out.ran.iter().map(|(c, _)| c.clone()).collect()
    }

    /// Lands `n` commits of `files` before the gated one.
    fn staging(&mut self, files: &[&[&str]]) {
        for (i, f) in files.iter().enumerate() {
            self.state.staging.push(SimCommit {
                id: CommitId(i as u32),
                landing: Landing::Ticket {
                    ticket: TicketId(10 + i as u32),
                    replayed: false,
                },
                areas: vec!["core".to_owned()],
                files: f.iter().map(|x| (*x).to_owned()).collect(),
                defects: Vec::new(),
                at: SimTime(0),
            });
            self.builds
                .cache
                .note_commit(&f.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>());
        }
    }
}

fn names(list: &[String]) -> Vec<&str> {
    list.iter().map(String::as_str).collect()
}

#[test]
fn the_always_set_runs_on_every_landing_that_touches_its_inputs() {
    let mut touching = rig(Vec::new());
    touching.gate(&request(&["src/a.rs"]));
    assert!(touching.ran().contains(&"a:x".to_owned()));

    let mut elsewhere = rig(Vec::new());
    elsewhere.gate(&request(&["docs/a.md"]));
    assert!(elsewhere.ran().is_empty());
    assert!(elsewhere.gate.outcome(T).unwrap().passed);
}

#[test]
fn a_check_above_the_threshold_runs_within_the_budget_and_one_past_it_is_left_to_the_tip() {
    let mut rig = rig(Vec::new());
    rig.gate(&request(&["src/a.rs"]));
    let out = rig.gate.outcome(T).unwrap();
    // `b:one` and `b:two` both score 1/600, above the threshold, but 600 + 600 is past 1,050:
    // one runs and the other is left. `c:cold` scores 0 and is left to the tip.
    let ran = rig.ran();
    assert_eq!(ran.iter().filter(|c| c.starts_with("b:")).count(), 1);
    assert!(out.left.contains(&"c:cold".to_owned()));
    assert_eq!(out.left.iter().filter(|c| c.starts_with("b:")).count(), 1);
    assert!(!rig.ran().contains(&"c:cold".to_owned()));
}

#[test]
fn a_stage_of_gate_forces_a_family_and_off_never_runs_it() {
    let mut forced = rig(Vec::new());
    forced
        .state
        .scenario
        .stage
        .insert("c".to_owned(), StageRule::At(StagePlace::Gate));
    forced.gate(&request(&["src/a.rs"]));
    assert!(forced.ran().contains(&"c:cold".to_owned()));

    let mut off = rig(Vec::new());
    off.state
        .scenario
        .stage
        .insert("b".to_owned(), StageRule::At(StagePlace::Off));
    off.state
        .scenario
        .stage
        .insert("a".to_owned(), StageRule::At(StagePlace::Off));
    off.gate(&request(&["src/a.rs"]));
    assert!(off.ran().is_empty());
}

#[test]
fn a_stage_of_tip_holds_a_family_that_the_score_would_run() {
    let mut rig = rig(Vec::new());
    rig.state
        .scenario
        .stage
        .insert("b".to_owned(), StageRule::At(StagePlace::Tip));
    rig.gate(&request(&["src/a.rs"]));
    assert!(!rig.ran().iter().any(|c| c.starts_with("b:")));
    assert!(
        rig.gate
            .outcome(T)
            .unwrap()
            .left
            .iter()
            .any(|c| c.starts_with("b:"))
    );
}

#[test]
fn a_detector_in_the_plan_fails_the_gate_and_one_outside_it_does_not() {
    let mut inside = rig(vec![defect(0, &["a:x"])]);
    inside.gate(&request(&["src/a.rs"]));
    let out = inside.gate.outcome(T).unwrap();
    assert!(!out.passed);
    assert_eq!(out.failed, vec!["a:x".to_owned()]);
    assert_eq!(out.defects, vec![DefectId(0)]);
    assert!(inside.log.iter().any(|r| matches!(
        r.what,
        Logged::GateEnded {
            ticket: T,
            attempt: 1,
            failures: 1
        }
    )));
    assert!(inside.log.iter().any(|r| matches!(
        r.what,
        Logged::DefectDetected {
            defect: DefectId(0),
            ..
        }
    )));

    // `c:cold` scores 0, so the gate leaves it to the tip and the defect passes the gate.
    let mut outside = rig(vec![defect(0, &["c:cold"])]);
    outside.gate(&request(&["src/a.rs"]));
    assert!(outside.gate.outcome(T).unwrap().passed);
}

#[test]
fn a_defect_already_on_the_base_is_the_tips_failure_and_not_the_changes() {
    let mut d = defect(0, &["a:x"]);
    d.landing = Some(TicketId(10));
    d.commit = Some(CommitId(0));
    let mut rig = rig(vec![d]);
    rig.staging(&[&["src/old.rs"]]);
    let mut req = request(&["src/a.rs"]);
    req.base = Some(CommitId(0));
    rig.gate(&req);
    assert!(rig.gate.outcome(T).unwrap().passed);
}

#[test]
fn first_stops_after_the_first_failed_family_and_all_runs_every_family() {
    // `a:x` (17 billion) is the cheapest family, so it is first; `b:one` follows.
    let defects = || vec![defect(0, &["a:x"]), defect(1, &["b:one", "b:two"])];
    let mut first = rig(defects());
    first.gate(&request(&["src/a.rs"]));
    let out = first.gate.outcome(T).unwrap();
    assert_eq!(out.failed_families, vec!["a".to_owned()]);
    assert_eq!(out.stopped, vec!["b".to_owned()]);
    assert_eq!(names(&first.ran()), vec!["a:x"]);

    let mut all = rig(defects());
    all.state.scenario.land.report = Report::All;
    all.gate(&request(&["src/a.rs"]));
    let out = all.gate.outcome(T).unwrap();
    assert_eq!(out.failed_families, vec!["a".to_owned(), "b".to_owned()]);
    assert!(out.stopped.is_empty());
    assert_eq!(out.failed.len(), 2);
}

#[test]
fn a_gate_starts_a_listing_then_a_batch_per_family_and_wakes_the_worker() {
    let mut rig = rig(Vec::new());
    rig.gate(&request(&["src/a.rs"]));
    let a: Vec<&CommandSpec> = rig
        .started
        .iter()
        .filter(|s| s.family.as_deref() == Some("a"))
        .collect();
    // The listing costs the family's cheapest recorded command, 2 s; the batch its one check,
    // 17 billion at 17 billion a CPU second.
    assert_eq!(a.len(), 2);
    assert_eq!(a[0].cpu_s, 2.0);
    assert!((a[1].cpu_s - 1.0).abs() < 1e-12);
    assert_eq!(a[1].max_parallel, 2.0);
    assert!(rig.started.iter().all(|s| s.verb == Verb::Check));
    assert!(rig.events.contains(&Event::AgentWake(SessionId(3))));
}

#[test]
fn a_gate_updates_the_check_book_by_area() {
    let mut rig = rig(vec![defect(0, &["a:x"])]);
    rig.gate(&request(&["src/a.rs"]));
    let area = rig.state.checks.get("a:x").unwrap().areas["core"];
    assert_eq!((area.runs, area.failures), (1, 1));
    // `report = first` stopped before `b`, which neither ran nor was recorded.
    let b = rig.state.checks.get("b:one").unwrap().areas["core"];
    assert_eq!((b.runs, b.failures), (10, 10));
}

#[test]
fn a_verdict_over_a_commit_with_no_overlap_lands_at_once_and_announces_it() {
    let mut rig = rig(Vec::new());
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    let step = rig.land(&req);
    assert_eq!(step, LandStep::Landed(CommitId(0)));
    assert_eq!(rig.state.staging.len(), 1);
    assert_eq!(rig.gate.landed(T), Some(CommitId(0)));
    assert!(rig.events.contains(&Event::StagingMoved(CommitId(0))));
    assert!(rig.log.iter().any(|r| matches!(
        r.what,
        Logged::Landed {
            ticket: T,
            commit: CommitId(0)
        }
    )));
}

#[test]
fn a_verdict_over_two_later_landings_runs_only_the_build_rechecks() {
    let mut rig = rig(Vec::new());
    rig.state
        .scenario
        .land
        .recheck_on_overlap
        .push("c:cold".to_owned());
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    assert!(rig.gate.outcome(T).unwrap().passed);
    // Two landings come in after the base (nothing) that share no file with the change.
    rig.staging(&[&["docs/one.md"], &["docs/two.md"]]);
    rig.started.clear();
    let step = rig.land(&req);
    assert_eq!(step, LandStep::Rechecking);
    // Only family `a` is declared to build, so only its checks run again: no `b`, and no `c`
    // since nothing overlaps.
    let families: Vec<_> = rig.started.iter().map(|s| s.family.as_deref()).collect();
    assert!(!families.is_empty() && families.iter().all(|f| *f == Some("a")));
    let out = rig.gate.outcome(T).unwrap();
    assert!(out.recheck && out.passed);
    assert_eq!(names(&rig.ran()), vec!["a:x"]);
    // The commit goes in after the rechecks, as a replayed landing.
    assert_eq!(rig.state.staging.len(), 3);
    assert!(matches!(
        rig.state.staging[2].landing,
        Landing::Ticket { replayed: true, .. }
    ));
}

#[test]
fn an_overlap_adds_the_named_check_to_the_rechecks() {
    let mut rig = rig(Vec::new());
    rig.state
        .scenario
        .land
        .recheck_on_overlap
        .push("c:cold".to_owned());
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    rig.staging(&[&["src/a.rs"]]);
    assert_eq!(rig.land(&req), LandStep::Rechecking);
    assert_eq!(names(&rig.ran()), vec!["a:x", "c:cold"]);
}

#[test]
fn a_failure_the_tip_already_had_does_not_hold_a_replayed_landing_back() {
    let mut d = defect(0, &["a:x"]);
    d.landing = Some(TicketId(10));
    d.commit = Some(CommitId(0));
    // The defect arrives with the later landing, so the base the gate judged on lacked it.
    let mut rig = rig(vec![d]);
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    assert!(rig.gate.outcome(T).unwrap().passed);
    rig.staging(&[&["docs/one.md"]]);
    // The recheck runs on the replayed change over the tip, which holds the defect; but it is
    // the tip's own failure, so it does not hold the change back.
    assert_eq!(rig.land(&req), LandStep::Rechecking);
    assert!(rig.gate.outcome(T).unwrap().passed);
    assert_eq!(rig.state.staging.len(), 2);
}

#[test]
fn strict_mode_asks_for_another_gate_when_a_landing_came_between() {
    let mut rig = rig(Vec::new());
    rig.state.scenario.land.mode = LandMode::Strict;
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    rig.staging(&[&["docs/one.md"]]);
    assert_eq!(rig.land(&req), LandStep::Stale);
    assert!(rig.state.staging.len() == 1 && rig.gate.landed(T).is_none());

    // On the new tip nothing touched the change's families, so a re-gate carries them over.
    let mut again = req.clone();
    again.base = Some(CommitId(0));
    again.carry = Some(super::Carry { base: None });
    rig.gate(&again);
    assert!(rig.ran().is_empty());
    assert_eq!(rig.land(&again), LandStep::Landed(CommitId(1)));
}

#[test]
fn an_express_landing_runs_the_express_command_and_no_check() {
    let mut rig = rig(vec![defect(0, &["a:x"])]);
    let mut req = request(&["ignite/src/lib.rs"]);
    req.express = true;
    rig.gate(&req);
    assert_eq!(rig.started.len(), 1);
    assert_eq!(rig.started[0].cpu_s, 30.0);
    assert_eq!(rig.started[0].family, None);
    assert!(rig.gate.outcome(T).unwrap().passed);
    assert_eq!(rig.land(&req), LandStep::Landed(CommitId(0)));
}

#[test]
fn the_freeze_holds_an_ordinary_landing() {
    let mut rig = rig(Vec::new());
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    rig.state.frozen = true;
    assert_eq!(rig.land(&req), LandStep::Frozen);
}

#[test]
fn a_second_gate_of_an_unchanged_change_answers_from_the_cache() {
    let mut rig = rig(Vec::new());
    let req = request(&["src/a.rs"]);
    rig.gate(&req);
    assert_eq!(rig.ran().len(), 2);
    rig.gate(&req);
    // Both checks the first gate passed are answered from the cache now. Its run lowered
    // `b:one`'s chance of failing (11 runs, 10 failures), so `b:two` outscores it, runs, and the
    // paid `b:one` is charged to the budget after it, which a charge for a paid check may pass.
    assert_eq!(names(&rig.ran()), vec!["b:two"]);
}

#[test]
fn a_recorded_gate_is_scaled_by_the_models_of_the_two_policies() {
    assert_eq!(adjust(10.0, 30.0, 15.0), 20.0);
    assert_eq!(adjust(10.0, 30.0, 0.0), 30.0);
    let rig = rig(Vec::new());
    let mut doubled = rig.state.clone();
    doubled.scenario.land.gate_seconds = 120.0;
    let req = request(&["src/a.rs"]);
    let ctx = Ctx {
        builds: &mut { rig.builds },
        defects: &mut { rig.defects },
    };
    let (now, then) = rig.gate.planned_billions(&req, &ctx, &doubled, rig.now);
    // 120 s allows 2,100 billion, so both `b` checks fit: 17 + 600 + 600 against 17 + 600.
    assert_eq!(now, 1217.0);
    assert_eq!(then, 617.0);
}
