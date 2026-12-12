//! Tip rounds on small fixtures, driven by a loop like the main one over the world, builds,
//! defects and tip parts. Each test checks the rows the run logs.

use ignite_core::score::{AreaRecord, Cost};

use super::{Tip, TipParts};
use crate::builds::Builds;
use crate::defects::Defects;
use crate::events::{CommitId, Effects, Event, EventQueue, Logged, Part, Stage, TicketId};
use crate::fixture::FixtureBuilder;
use crate::scenario::{RevertOn, Scenario, StageRule};
use crate::snapshot::{Manifest, Snapshot, TipRound};
use crate::state::{CheckRecord, Landing, SimCommit, SimTicket, State, TicketStatus};
use crate::time::{SimTime, Span};
use crate::world::{Verb, World};

/// The parts a tip round needs, and the queue that drives them.
struct Run {
    queue: EventQueue,
    state: State,
    world: World,
    builds: Builds,
    defects: Defects,
    tip: Tip,
    log: Vec<(SimTime, Logged)>,
    snapshot: Snapshot,
    now: SimTime,
}

impl Run {
    fn new(snapshot: Snapshot, scenario: &Scenario) -> Self {
        let mut state = State::new(scenario.clone());
        for (i, t) in snapshot.tickets.iter().enumerate() {
            let id = TicketId(i as u32);
            state.tickets.insert(
                id,
                SimTicket {
                    id,
                    name: t.id.clone(),
                    epic: None,
                    product: t.product,
                    priority: t.priority,
                    status: TicketStatus::Landed,
                },
            );
        }
        for check in &snapshot.checks {
            let record = CheckRecord {
                family: check.family.clone(),
                cost: Cost::Billions(check.median_cost.unwrap_or(0.0)),
                areas: [(
                    "core".to_owned(),
                    AreaRecord {
                        runs: 10,
                        failures: 1,
                    },
                )]
                .into(),
                on: true,
                protected: check.protected,
            };
            state.checks.insert(check.name.clone(), record);
        }
        Run {
            queue: EventQueue::new(),
            world: World::new(&snapshot, scenario, 1),
            builds: Builds::new(&snapshot, scenario, 1),
            defects: Defects::new(&snapshot, scenario, 1),
            tip: Tip::new(&snapshot, scenario, 1),
            state,
            log: Vec::new(),
            now: SimTime::from_timestamp(snapshot.meta.warmup_from),
            snapshot,
        }
    }

    fn at(&self, hours: f64) -> SimTime {
        SimTime::from_timestamp(self.snapshot.meta.warmup_from)
            + Span::from_secs_f64(hours * 3600.0)
    }

    /// Lands snapshot ticket `ticket` on `staging` at `hours`, after handling every event before
    /// then, so landings at one moment all reach the round that moment starts.
    fn land(&mut self, ticket: u32, hours: f64, replayed: bool) {
        let at = self.at(hours);
        self.run_until(SimTime(at.0 - 1));
        let row = &self.snapshot.tickets[ticket as usize];
        let id = CommitId(self.state.staging.len() as u32);
        self.state.staging.push(SimCommit {
            id,
            landing: Landing::Ticket {
                ticket: TicketId(ticket),
                replayed,
            },
            areas: row.areas.clone(),
            files: row.files.clone(),
            defects: Vec::new(),
            at,
        });
        self.queue.push(at, Event::StagingMoved(id));
    }

    /// Handles every event up to `hours`.
    fn run(&mut self, hours: f64) {
        let at = self.at(hours);
        self.run_until(at);
    }

    fn run_until(&mut self, until: SimTime) {
        while self.queue.peek_time().is_some_and(|t| t <= until) {
            let (now, event) = self.queue.pop().expect("an event is due");
            self.now = now;
            let mut fx = Effects::default();
            self.world.handle(now, &event, &mut self.state, &mut fx);
            self.builds.handle(now, &event, &mut self.state, &mut fx);
            self.defects.handle(now, &event, &mut self.state, &mut fx);
            let mut parts = TipParts {
                defects: &mut self.defects,
                builds: &mut self.builds,
            };
            self.tip
                .step(now, &event, &mut self.state, &mut parts, &mut fx);
            while !fx.start.is_empty() {
                for spec in std::mem::take(&mut fx.start) {
                    self.world.start(now, spec, &mut self.state, &mut fx);
                }
            }
            for (at, next) in fx.at {
                self.queue.push(at.max(now), next);
            }
            self.log
                .extend(fx.log.into_iter().map(|row| (row.at, row.what)));
        }
    }

    /// The logged rows other than commands, defects introduced and tickets filed, in order.
    fn moves(&self) -> Vec<Logged> {
        self.log
            .iter()
            .map(|(_, what)| what.clone())
            .filter(|what| {
                matches!(
                    what,
                    Logged::GreenMoved { .. }
                        | Logged::MasterMoved { .. }
                        | Logged::TipRoundEnded { .. }
                        | Logged::RegressionFiled { .. }
                        | Logged::Reverted { .. }
                )
            })
            .map(|what| match what {
                // Seconds and instructions are checked apart.
                Logged::MasterMoved { commit, .. } => Logged::MasterMoved {
                    commit,
                    pre_master_s: 0.0,
                    billions_before: 0.0,
                },
                other => other,
            })
            .collect()
    }

    /// The start of each finished command of `verb`, in order.
    fn started(&self, verb: Verb) -> Vec<SimTime> {
        self.log
            .iter()
            .filter_map(|(_, what)| match what {
                Logged::CommandFinished { spec, started, .. } if spec.verb == verb => {
                    Some(*started)
                }
                _ => None,
            })
            .collect()
    }

    fn when(&self, wanted: impl Fn(&Logged) -> bool) -> Option<SimTime> {
        self.log.iter().find(|(_, w)| wanted(w)).map(|(at, _)| *at)
    }
}

/// One tip machine with 8 cores, ticket `T0` to `T2` changing area `core`, and the checks
/// given as (name, billions, protected).
fn fixture(checks: &[(&str, f64, bool)]) -> FixtureBuilder {
    let mut f = FixtureBuilder::new()
        .machine("m1", 8, 2)
        .ticket("T0", true, &["core"])
        .ticket("T1", true, &["core"])
        .ticket("T2", true, &["core"]);
    for (name, billions, protected) in checks {
        let family = name.split_once(':').map_or("", |(f, _)| f);
        f = f.check(name, family, *billions);
        f.snapshot_mut().checks.last_mut().unwrap().protected = *protected;
    }
    let at = f.at(0.0);
    f.snapshot_mut().tip_rounds.push(TipRound {
        id: 1,
        commit_sha: "c0".to_owned(),
        machine: "m1".to_owned(),
        at,
        wall_s: 60.0,
        ran: 0,
        cached: 0,
        checks_s: 0.0,
        listing_s: 0.0,
        building_s: 0.0,
        waiting_s: 0.0,
    });
    f
}

/// Makes ticket `culprit`'s landing bring a defect that `check` detects.
fn defect(mut f: FixtureBuilder, check: &str, culprit: &str) -> FixtureBuilder {
    f = f.regression(check, "R1", "bad", "good", 0.0);
    f.snapshot_mut()
        .regressions
        .last_mut()
        .unwrap()
        .culprit_ticket = Some(culprit.to_owned());
    f
}

fn master(commit: u32) -> Logged {
    Logged::MasterMoved {
        commit: CommitId(commit),
        pre_master_s: 0.0,
        billions_before: 0.0,
    }
}

fn ended(commit: u32, passed: bool) -> Logged {
    Logged::TipRoundEnded {
        machine: crate::events::MachineId(0),
        commit: CommitId(commit),
        passed,
    }
}

fn regression(check: &str, culprit: Option<u32>, ticket: u32) -> Logged {
    Logged::RegressionFiled {
        check: check.to_owned(),
        culprit: culprit.map(CommitId),
        ticket: TicketId(ticket),
    }
}

fn reverted(culprit: u32, revert: u32) -> Logged {
    Logged::Reverted {
        culprit: CommitId(culprit),
        revert: CommitId(revert),
    }
}

#[test]
fn a_clean_tip_moves_green_then_master() {
    let mut run = Run::new(
        fixture(&[("unit:a", 34.0, false)]).build(),
        &Scenario::default(),
    );
    run.land(0, 1.0, false);
    run.run(2.0);
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            master(0),
            ended(0, true)
        ]
    );
    // The one check, 34 billion instructions, ran before the move and is all it counts.
    let moved = run.log.iter().find_map(|(at, w)| match w {
        Logged::MasterMoved {
            pre_master_s,
            billions_before,
            ..
        } => Some((*at, *pre_master_s, *billions_before)),
        _ => None,
    });
    let (at, waited, billions) = moved.unwrap();
    assert!((billions - 34.0).abs() < 1e-9, "{billions}");
    assert!((waited - at.secs_since(run.at(1.0))).abs() < 1e-9);
    assert_eq!(run.state.master, Some(CommitId(0)));
    assert_eq!(run.state.green, Some(CommitId(0)));
}

#[test]
fn a_defect_before_master_holds_it_and_files_a_regression() {
    let f = defect(fixture(&[("unit:a", 34.0, false)]), "unit:a", "T0");
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 1.0, false);
    run.run(5.0);
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            regression("unit:a", Some(0), 3),
            ended(0, false)
        ]
    );
    assert_eq!(run.state.master, None);
    // The one candidate is the culprit with nothing run.
    assert!(run.started(Verb::Search).is_empty());
    assert!(run.log.iter().any(|(_, w)| matches!(
        w,
        Logged::DefectDetected {
            stage: Stage::Tip,
            ..
        }
    )));
    // `defer_unproven` switches off a check with no product catch when its regression is filed.
    assert!(!run.state.checks.get("unit:a").unwrap().on);
}

#[test]
fn a_protected_check_is_not_deferred() {
    let f = defect(fixture(&[("unit:a", 34.0, true)]), "unit:a", "T0");
    let mut scenario = Scenario::default();
    scenario.revert.stall_minutes = crate::scenario::Limit::Off(crate::scenario::Never::Off);
    let mut run = Run::new(f.build(), &scenario);
    run.land(0, 1.0, false);
    run.run(5.0);
    assert!(run.state.checks.get("unit:a").unwrap().on);
    assert_eq!(run.state.regressions.len(), 1);
}

#[test]
fn a_defect_found_after_master_files_a_regression_without_holding_it() {
    let f = defect(fixture(&[("unit:a", 34.0, false)]), "unit:a", "T0");
    let mut scenario = Scenario::default();
    // No budget: the check is past it and runs after `master` moves.
    scenario.tip.billions = 0.0;
    let mut run = Run::new(f.build(), &scenario);
    run.land(0, 1.0, false);
    run.run(5.0);
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            master(0),
            regression("unit:a", Some(0), 3),
            ended(0, true)
        ]
    );
    assert!(run.log.iter().any(|(_, w)| matches!(
        w,
        Logged::DefectDetected {
            stage: Stage::Post,
            ..
        }
    )));
}

#[test]
fn a_failed_build_check_reverts_its_only_candidate_with_nothing_run() {
    let mut f = defect(fixture(&[("build:x", 34.0, false)]), "build:x", "T0");
    f.snapshot_mut().manifests.push(Manifest {
        moment: "to".to_owned(),
        commit_sha: "repo0".to_owned(),
        path: "checks/a.toml".to_owned(),
        text: r#"
[family.build]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run {checks}"
inputs = ["core"]
builds = true
"#
        .to_owned(),
    });
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 1.0, false);
    run.run(5.0);
    assert_eq!(
        run.moves(),
        [
            reverted(0, 1),
            ended(0, false),
            Logged::GreenMoved {
                commit: CommitId(1)
            },
            master(1),
            ended(1, true)
        ]
    );
    assert!(run.started(Verb::Search).is_empty());
    assert_eq!(
        run.state.tickets[&TicketId(0)].status,
        TicketStatus::Ready,
        "the culprit's ticket reopens for its redo"
    );
}

#[test]
fn three_candidates_are_bisected_in_two_runs() {
    let f = defect(fixture(&[("unit:a", 34.0, false)]), "unit:a", "T0");
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 1.0, false);
    run.land(1, 1.0, false);
    run.land(2, 1.0, false);
    run.run(5.0);
    assert_eq!(run.started(Verb::Search).len(), 2);
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(2)
            },
            regression("unit:a", Some(0), 3),
            ended(2, false)
        ]
    );
}

#[test]
fn a_stalled_master_reverts_a_proven_culprit_after_the_wait() {
    let f = defect(fixture(&[("unit:a", 34.0, true)]), "unit:a", "T0");
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 1.0, false);
    run.run(2.0);
    // Before the wait, the failure has its regression ticket and `master` stays.
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            regression("unit:a", Some(0), 3),
            ended(0, false)
        ]
    );
    run.run(5.0);
    let at = run.when(|w| matches!(w, Logged::Reverted { .. }));
    assert_eq!(at, Some(run.at(3.0)), "120 minutes after the landing");
    assert!(run.moves().contains(&reverted(0, 1)));
    assert!(run.moves().contains(&master(1)));
    assert!(run.state.regressions.is_empty(), "the revert closes it");
}

#[test]
fn on_regression_always_reverts_at_once() {
    let f = defect(fixture(&[("unit:a", 34.0, false)]), "unit:a", "T0");
    let mut scenario = Scenario::default();
    scenario.revert.on_regression = RevertOn::Always;
    let mut run = Run::new(f.build(), &scenario);
    run.land(0, 1.0, false);
    run.run(5.0);
    assert_eq!(
        run.moves()[..3],
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            reverted(0, 1),
            ended(0, false),
        ]
    );
    assert!(run.moves().contains(&master(1)));
    assert!(
        !run.moves()
            .iter()
            .any(|m| matches!(m, Logged::RegressionFiled { .. }))
    );
}

#[test]
fn a_family_every_six_hours_runs_on_its_schedule() {
    let f = fixture(&[("unit:a", 34.0, false), ("nightly:a", 170.0, false)]);
    let mut scenario = Scenario::default();
    scenario
        .stage
        .insert("nightly".to_owned(), StageRule::Every { every_hours: 6.0 });
    let mut run = Run::new(f.build(), &scenario);
    run.land(0, 1.0, false);
    run.run(14.0);
    assert_eq!(run.started(Verb::Run), [run.at(7.0), run.at(13.0)]);
    // Rounds leave the family to its schedule.
    let in_rounds = run.log.iter().any(|(_, w)| {
        matches!(w, Logged::CommandFinished { spec, .. }
            if spec.verb == Verb::Tip && spec.family.as_deref() == Some("nightly"))
    });
    assert!(!in_rounds);
}

/// The instructions run before the first `master` move of a clean round over `checks`, with a
/// budget of `billions`, when `ran_today` checks have a run in `check_days` on the warm-up's day.
fn first_billions_before(checks: &[(&str, f64, bool)], billions: f64, ran_today: bool) -> f64 {
    let mut f = fixture(checks);
    if ran_today {
        let day = f.at(0.0).day();
        for (name, ..) in checks {
            f.snapshot_mut().check_days.push(crate::snapshot::CheckDay {
                day: day.clone(),
                check_name: (*name).to_owned(),
                stage: "tip".to_owned(),
                runs: 1,
                failures: 0,
                cpu_s: 1.0,
            });
        }
    }
    let mut scenario = Scenario::default();
    scenario.tip.billions = billions;
    let mut run = Run::new(f.build(), &scenario);
    // The last check has never failed, so it scores nothing and is past any budget.
    let last = checks.last().expect("a check").0;
    for area in run.state.checks.get_mut(last).unwrap().areas.values_mut() {
        area.failures = 0;
    }
    run.land(0, 1.0, false);
    run.run(5.0);
    run.log
        .iter()
        .find_map(|(_, w)| match w {
            Logged::MasterMoved {
                billions_before, ..
            } => Some(*billions_before),
            _ => None,
        })
        .expect("master moved")
}

#[test]
fn checks_with_a_run_before_the_warm_up_are_not_stale_in_the_first_round() {
    // With a budget of 20 billion, `unit:a` (34) does not fit and `other:b` (5), which never
    // failed, scores nothing: both are past the budget. With no result, each counts as stale,
    // and `other:b` fits in the quarter of the budget that stale checks may take.
    let checks = [("unit:a", 34.0, false), ("other:b", 5.0, false)];
    assert!((first_billions_before(&checks, 20.0, false) - 5.0).abs() < 1e-9);
    // Their runs on the warm-up's day in `check_days` are their newest results: nothing is stale.
    assert!(first_billions_before(&checks, 20.0, true).abs() < 1e-9);
}

/// The family `unit` reads only `core`.
fn unit_reads_core(f: &mut FixtureBuilder) {
    f.snapshot_mut().manifests.push(Manifest {
        moment: "to".to_owned(),
        commit_sha: "repo0".to_owned(),
        path: "checks/a.toml".to_owned(),
        text: r#"
[family.unit]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run {checks}"
inputs = ["core"]
"#
        .to_owned(),
    });
}

#[test]
fn a_round_that_builds_a_product_ends_and_moves_master() {
    let mut f = fixture(&[("unit:a", 34.0, false)]);
    f.snapshot_mut().manifests.push(Manifest {
        moment: "to".to_owned(),
        commit_sha: "repo0".to_owned(),
        path: "checks/a.toml".to_owned(),
        text: r#"
[product.p]
build = "make"
inputs = ["src"]
outputs = ["out"]

[family.unit]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["p"]
list = "list"
run = "run {checks}"
inputs = ["core"]
"#
        .to_owned(),
    });
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 1.0, false);
    run.run(4.0);
    assert_eq!(run.started(Verb::Build).len(), 1);
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            master(0),
            ended(0, true)
        ]
    );
}

#[test]
fn a_failed_round_moves_master_to_the_newest_ancestor_with_passing_results() {
    // T0 lands and passes. Then T3, which changes only `docs`, and T1, which breaks `unit:a`,
    // land together.
    let mut f =
        defect(fixture(&[("unit:a", 34.0, false)]), "unit:a", "T1").ticket("T3", true, &["docs"]);
    unit_reads_core(&mut f);
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 2.0, false);
    run.run(3.0);
    run.land(3, 4.0, false);
    run.land(1, 4.0, false);
    run.run(8.0);
    // `unit:a` passed at T0 and T3 left its inputs alone, so its pass holds for T3's exact
    // inputs: the failed round at T1 moves `master` to T3.
    assert_eq!(
        run.moves(),
        [
            Logged::GreenMoved {
                commit: CommitId(0)
            },
            master(0),
            ended(0, true),
            Logged::GreenMoved {
                commit: CommitId(2)
            },
            regression("unit:a", Some(2), 4),
            master(1),
            ended(2, false),
        ]
    );
}

#[test]
fn a_failed_round_moves_master_nowhere_when_the_ancestor_changed_the_checks_inputs() {
    // As above, but the landing between `master` and the culprit, T2, changes `core`.
    let mut f = defect(fixture(&[("unit:a", 34.0, false)]), "unit:a", "T1");
    unit_reads_core(&mut f);
    let mut run = Run::new(f.build(), &Scenario::default());
    run.land(0, 2.0, false);
    run.run(3.0);
    run.land(2, 4.0, false);
    run.land(1, 4.0, false);
    run.run(8.0);
    assert_eq!(run.state.master, Some(CommitId(0)));
}
