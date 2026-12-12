// The expected costs are exact: each is a sum of small integers or a hand-computed least-squares
// line, which floating point represents without error.
#![allow(clippy::float_cmp)]

use std::collections::BTreeMap;

use ignite_core::manifest::InputPattern;

use super::cache::{ResultCache, measure_probability};
use super::cost::{BuildCosts, Fit, fit_with};
use super::inputs::Inputs;
use super::trees::Trees;
use super::{Builds, TipBuild, adjust_recorded};
use crate::events::{CommitId, MachineId, TicketId};
use crate::fixture::FixtureBuilder;
use crate::snapshot::{Build, CheckDay, Manifest, Tip};
use crate::time::SimTime;

fn path(p: &str) -> InputPattern {
    InputPattern::Path(p.to_owned())
}

/// Product `p` reads `src/`; family `f` reads `src/` and family `g` reads `docs/`.
fn inputs() -> Inputs {
    Inputs {
        products: BTreeMap::from([("p".to_owned(), vec![path("src")])]),
        families: BTreeMap::from([
            ("f".to_owned(), vec![path("src")]),
            ("g".to_owned(), vec![path("docs")]),
        ]),
    }
}

/// Cold cost 500 s; warm `20 + 10 n`.
fn costs() -> BuildCosts {
    BuildCosts {
        fits: BTreeMap::from([(
            "p".to_owned(),
            Fit {
                a: 20.0,
                k: 10.0,
                samples: 12,
                pooled: false,
            },
        )]),
        cold_any: BTreeMap::from([("p".to_owned(), 500.0)]),
        cold_pooled: 500.0,
        parallel_pooled: 4.0,
        ..BuildCosts::default()
    }
}

fn builds(shared: bool, probability: f64) -> Builds {
    let cache = ResultCache::new(
        7,
        inputs(),
        BTreeMap::from([("f".to_owned(), probability), ("g".to_owned(), probability)]),
        BTreeMap::from([
            ("f:one".to_owned(), "f".to_owned()),
            ("g:one".to_owned(), "g".to_owned()),
        ]),
    );
    Builds::with_parts(
        Trees::new(&[2]),
        costs(),
        cache,
        vec!["fleet".to_owned()],
        shared,
    )
}

/// Notes commits, each changing the one file given.
fn land(b: &mut Builds, files: &[&str]) {
    for f in files {
        b.cache.note_commit(&[(*f).to_owned()]);
    }
}

#[test]
fn a_tree_that_never_built_the_product_pays_the_cold_cost() {
    let mut b = builds(true, 1.0);
    land(&mut b, &["src/a.rs"]);
    let tree = b
        .lease(MachineId(0), TicketId(0), CommitId(0), true)
        .unwrap();
    assert_eq!(b.build_cost("p", tree, CommitId(0), 1.0), (500.0, 4.0));
}

#[test]
fn a_warm_build_pays_for_the_landings_that_touch_the_product() {
    let mut b = builds(true, 1.0);
    // Commit 0 is the build; of the four after it, three touch `src`.
    land(
        &mut b,
        &["src/a.rs", "src/b.rs", "docs/x.md", "src/c.rs", "src/d.rs"],
    );
    let tree = b
        .lease(MachineId(0), TicketId(0), CommitId(0), true)
        .unwrap();
    b.trees.built(tree, "p", CommitId(0));
    assert_eq!(b.build_cost("p", tree, CommitId(0), 1.0).0, 20.0);
    assert_eq!(
        b.build_cost("p", tree, CommitId(4), 1.0).0,
        20.0 + 10.0 * 3.0
    );
}

#[test]
fn a_warm_build_costs_no_more_than_a_cold_one() {
    let mut b = builds(true, 1.0);
    land(&mut b, &["src/a.rs"; 100]);
    let tree = b
        .lease(MachineId(0), TicketId(0), CommitId(0), true)
        .unwrap();
    b.trees.built(tree, "p", CommitId(0));
    assert_eq!(b.build_cost("p", tree, CommitId(99), 1.0).0, 500.0);
}

#[test]
fn a_compiling_lease_takes_the_nearest_tree_and_another_the_farthest() {
    let mut trees = Trees::new(&[3]);
    let a = trees
        .lease(MachineId(0), TicketId(0), CommitId(0), true)
        .unwrap();
    let b = trees
        .lease(MachineId(0), TicketId(1), CommitId(0), true)
        .unwrap();
    assert_eq!(
        trees
            .lease(MachineId(0), TicketId(9), CommitId(0), true)
            .map(|t| t.0),
        Some(2)
    );
    assert_eq!(
        trees.lease(MachineId(0), TicketId(9), CommitId(0), true),
        None
    );
    trees.release(super::TreeId(2));
    trees.built(a, "p", CommitId(8));
    trees.built(b, "p", CommitId(3));
    trees.release(a);
    trees.release(b);
    // At tip 10: `a` is 2 behind, `b` 7, and the third tree never built.
    assert_eq!(
        trees.lease(MachineId(0), TicketId(2), CommitId(10), true),
        Some(a)
    );
    assert_eq!(
        trees.lease(MachineId(0), TicketId(3), CommitId(10), false),
        Some(super::TreeId(2))
    );
    assert_eq!(
        trees.lease(MachineId(0), TicketId(4), CommitId(10), false),
        Some(b)
    );
}

#[test]
fn the_fit_recovers_known_costs_from_build_records() {
    // Thirteen commits, c0 to c12; the even ones change `src`, the odd ones `docs`.
    let mut fixture = FixtureBuilder::new().machine("m", 8, 2);
    for i in 0..13 {
        let area = if i % 2 == 0 { "src" } else { "docs" };
        fixture = fixture.ticket(&format!("t{i}"), true, &[area]);
    }
    // One tree builds `p` at c0, then at commits further and further ahead, 11 warm samples.
    let at = [0, 1, 2, 4, 5, 7, 8, 9, 10, 11, 12, 12];
    for _ in at {
        fixture = fixture.command(
            "m",
            "t0",
            "s",
            "build",
            "agent",
            Some("p"),
            1.0,
            (100.0, 0.0),
        );
    }
    let snap = fixture.snapshot_mut();
    for i in 0..13 {
        snap.tickets[i].commits = vec![format!("c{i}")];
        snap.tips.push(Tip {
            commit_sha: format!("c{i}"),
            seen: snap.meta.warmup_from.plus_seconds(60.0 * i as f64),
            verified: None,
            state: "green".to_owned(),
        });
    }
    let (a, k) = (30.0, 12.5);
    let mut previous = None;
    for (index, commit) in at.iter().enumerate() {
        // The landings after the last build that touch `src`: the even commits.
        let n = previous.map_or(0, |p: usize| {
            (p + 1..=*commit).filter(|c| c % 2 == 0).count()
        });
        let command = &mut snap.commands[index];
        command.started = command.started.plus_seconds(60.0 * index as f64);
        command.commit_sha = Some(format!("c{commit}"));
        command.cpu_s = if previous.is_none() {
            900.0
        } else {
            a + k * n as f64
        };
        snap.builds.push(Build {
            command: command.id,
            units: 100,
            rebuilt: if previous.is_none() { 100 } else { 5 },
            rebuilt_cpu_s: 0.0,
            total_cpu_s: command.cpu_s,
        });
        previous = Some(*commit);
    }
    let snapshot = fixture.build();
    let window = (
        SimTime::from_timestamp(snapshot.meta.warmup_from),
        SimTime::from_timestamp(snapshot.meta.window_to),
    );
    let fitted = fit_with(&snapshot, &inputs(), window);
    let fit = fitted.fits["p"];
    assert_eq!(fit.samples, 11);
    assert!(!fit.pooled);
    assert!((fit.a - a).abs() < 1e-9, "a = {}", fit.a);
    assert!((fit.k - k).abs() < 1e-9, "k = {}", fit.k);
    assert_eq!(fitted.cold("p", "fleet"), 900.0);
    assert!(
        fitted
            .explain()
            .contains("p: a 30.0 s, k 12.50 s per landing, 11 samples")
    );
}

#[test]
fn a_product_with_few_samples_uses_the_pooled_fit() {
    let fitted = fit_with(
        &FixtureBuilder::new().build(),
        &inputs(),
        (SimTime(0), SimTime(u64::MAX)),
    );
    assert!(fitted.fits.is_empty());
    assert_eq!(fitted.cost("p", "fleet", None), 0.0);
}

#[test]
fn shared_tip_builds_build_each_product_once() {
    let needs = vec![
        ("f".to_owned(), vec!["p".to_owned()]),
        ("g".to_owned(), vec!["p".to_owned()]),
    ];
    let one = |product: &str, family: Option<&str>| TipBuild {
        product: product.to_owned(),
        family: family.map(str::to_owned),
    };
    assert_eq!(builds(true, 1.0).tip_builds(&needs), vec![one("p", None)]);
    assert_eq!(
        builds(false, 1.0).tip_builds(&needs),
        vec![one("p", Some("f")), one("p", Some("g"))]
    );
}

#[test]
fn a_landing_that_touches_no_input_of_a_family_keeps_its_results() {
    let mut b = builds(true, 1.0);
    land(&mut b, &["src/a.rs", "docs/x.md", "docs/y.md", "src/b.rs"]);
    b.cache.record_run("f:one", CommitId(0));
    b.cache.record_run("g:one", CommitId(0));
    // Commits 1 and 2 touch only `docs`, which `f` does not read.
    assert!(b.cache.cached("f:one", CommitId(2)));
    assert!(!b.cache.cached("g:one", CommitId(1)));
    // Commit 3 touches `src`, and every check of a touched family is affected.
    assert!(!b.cache.cached("f:one", CommitId(3)));
    assert!(!b.cache.cached("f:never-ran", CommitId(0)));
    assert!(b.cache.affected(CommitId(1), "f", ["f:one"]).is_empty());
}

#[test]
fn the_same_seed_gives_the_same_affected_sets() {
    let names: Vec<String> = (0..200).map(|i| format!("f:{i}")).collect();
    let sets = |seed: u64| {
        let mut cache = ResultCache::new(
            seed,
            inputs(),
            BTreeMap::from([("f".to_owned(), 0.3)]),
            BTreeMap::new(),
        );
        for _ in 0..5 {
            cache.note_commit(&["src/a.rs".to_owned()]);
        }
        (0..5)
            .map(|c| cache.affected(CommitId(c), "f", names.iter().map(String::as_str)))
            .collect::<Vec<_>>()
    };
    let first = sets(1);
    assert_eq!(first, sets(1));
    assert_ne!(first, sets(2));
    // About 30% of the checks are affected at each landing.
    for set in &first {
        assert!((30..90).contains(&set.len()), "{}", set.len());
    }
}

#[test]
fn the_probability_is_checks_run_per_round_and_check() {
    let mut fixture = FixtureBuilder::new()
        .machine("m", 8, 2)
        .check("f:a", "f", 1.0)
        .check("f:b", "f", 1.0);
    for _ in 0..4 {
        fixture = fixture.command("m", "t", "s", "land", "land", Some("f"), 60.0, (10.0, 10.0));
    }
    let snap = fixture.snapshot_mut();
    snap.check_days.push(CheckDay {
        day: "2026-12-03".to_owned(),
        check_name: "f:a".to_owned(),
        stage: "gate".to_owned(),
        runs: 2,
        failures: 0,
        cpu_s: 1.0,
    });
    let snapshot = fixture.build();
    let window = (
        SimTime::from_timestamp(snapshot.meta.window_from),
        SimTime::from_timestamp(snapshot.meta.window_to),
    );
    // Two runs over four rounds of two checks.
    assert_eq!(measure_probability(&snapshot, window)["f"], 0.25);
}

#[test]
fn the_probability_counts_rounds_only_on_days_that_check_days_holds() {
    // Two rounds on the warm-up's first day and two a day later; `check_days` holds only the
    // later day, where one check of two ran in the two rounds: 2 / (2 * 2) = 0.5, not 2 / (4 * 2).
    let mut fixture = FixtureBuilder::new()
        .machine("m", 8, 2)
        .check("f:a", "f", 1.0)
        .check("f:b", "f", 1.0);
    for hour in [2.0, 3.0, 26.0, 27.0] {
        fixture = fixture.command("m", "t", "s", "land", "land", Some("f"), hour, (10.0, 10.0));
    }
    let held_day = SimTime::from_timestamp(fixture.at(26.0)).timestamp().day();
    let snap = fixture.snapshot_mut();
    snap.check_days.push(CheckDay {
        day: held_day,
        check_name: "f:a".to_owned(),
        stage: "gate".to_owned(),
        runs: 2,
        failures: 0,
        cpu_s: 1.0,
    });
    let snapshot = fixture.build();
    let window = (
        SimTime::from_timestamp(snapshot.meta.warmup_from),
        SimTime::from_timestamp(snapshot.meta.window_to),
    );
    assert_eq!(measure_probability(&snapshot, window)["f"], 0.5);
    // A window that holds no day of `check_days` leaves every family at 1.
    let early = (
        window.0,
        SimTime::from_timestamp(snapshot.meta.warmup_from.plus_seconds(20.0 * 3600.0)),
    );
    assert_eq!(measure_probability(&snapshot, early)["f"], 1.0);
}

#[test]
fn inputs_come_from_the_manifests_in_force() {
    let mut fixture = FixtureBuilder::new();
    fixture.snapshot_mut().manifests.push(Manifest {
        moment: "to".to_owned(),
        commit_sha: "repo0".to_owned(),
        path: "checks/a.toml".to_owned(),
        text: r#"
[product.p]
build = "make"
inputs = ["src"]
outputs = ["out"]

[family.f]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["p"]
list = "list"
run = "run {checks}"
inputs = ["tests"]
"#
        .to_owned(),
    });
    let inputs = Inputs::from_snapshot(&fixture.build());
    assert_eq!(inputs.products["p"], vec![path("src")]);
    assert_eq!(inputs.families["f"], vec![path("tests"), path("src")]);
}

#[test]
fn a_recorded_build_scales_by_the_models_ratio() {
    assert_eq!(adjust_recorded(100.0, 50.0, 200.0), 25.0);
    assert_eq!(adjust_recorded(100.0, 50.0, 0.0), 50.0);
}

/// A snapshot whose records before the calibration window's end (2026-12-08 00:00 PT, hour 168
/// after the warm-up) say one thing and whose records after it say another.
fn two_halves() -> crate::snapshot::Snapshot {
    let mut fixture = FixtureBuilder::new()
        .machine("m", 8, 2)
        .check("f:a", "f", 1.0)
        .check("f:b", "f", 1.0);
    // Before: one cold build of `p` at 100 s, and 4 gate commands of `f` at 10 s with 2 runs.
    // After: a cold build at 900 s, and 4 gate commands at 50 s with 8 runs.
    for hour in [10.0, 200.0] {
        fixture = fixture.command("m", "t", "s", "build", "agent", Some("p"), hour, (1.0, 0.0));
        for _ in 0..4 {
            fixture = fixture.command("m", "t", "s", "land", "land", Some("f"), hour, (5.0, 0.0));
        }
    }
    let snap = fixture.snapshot_mut();
    for c in &mut snap.commands {
        let late = c.started > snap.meta.warmup_from.plus_seconds(168.0 * 3600.0);
        c.cpu_s = match (c.verb.as_str(), late) {
            ("build", false) => 100.0,
            ("build", true) => 900.0,
            (_, false) => 10.0,
            (_, true) => 50.0,
        };
        if c.verb == "build" {
            snap.builds.push(Build {
                command: c.id,
                units: 100,
                rebuilt: 100,
                rebuilt_cpu_s: 0.0,
                total_cpu_s: c.cpu_s,
            });
        }
    }
    for (day, runs) in [("2026-12-01", 2), ("2026-12-09", 8)] {
        snap.check_days.push(CheckDay {
            day: day.to_owned(),
            check_name: "f:a".to_owned(),
            stage: "gate".to_owned(),
            runs,
            failures: 0,
            cpu_s: 1.0,
        });
    }
    fixture.build()
}

fn scenario_over(from: &str, to: &str) -> crate::scenario::Scenario {
    let mut scenario = crate::scenario::Scenario::default();
    scenario.sim.from = from.to_owned();
    scenario.sim.to = to.to_owned();
    scenario
}

#[test]
fn fits_do_not_depend_on_the_scenarios_window_and_read_nothing_after_fit_to() {
    let snapshot = two_halves();
    let calibration = scenario_over("2026-12-03T00:00:00-08:00", "2026-12-08T00:00:00-08:00");
    let held_out = scenario_over("2026-12-08T00:00:00-08:00", "2026-12-10T12:00:00-08:00");
    // The same costs and probabilities whichever days the run measures.
    let explain = |s: &crate::scenario::Scenario| Builds::new(&snapshot, s, 1).explain();
    assert_eq!(explain(&calibration), explain(&held_out));
    let builds = Builds::new(&snapshot, &held_out, 1);
    // Only the cold build before `fit_to` counts: 100 s, not 900 s or their median.
    assert_eq!(builds.costs.cold("p", "fleet"), 100.0);
    // 2 runs over 4 gate commands of 2 checks, and the 8 later runs are left out.
    assert_eq!(
        measure_probability(&snapshot, (SimTime(0), held_out.fit_to().unwrap()))["f"],
        0.25
    );
    // The other fits read the same days.
    let fit_to = held_out.fit_to().unwrap();
    let gate = crate::gate::costs::GateCosts::from_snapshot(&snapshot, fit_to);
    assert_eq!(gate.family("f").median_cpu_s, 10.0);
    // A later `fit_to` does see the later records, so the cut is what excludes them.
    let mut later = calibration.clone();
    later.sim.fit_to = "2026-12-11T00:00:00-08:00".to_owned();
    assert_eq!(
        Builds::new(&snapshot, &later, 1).costs.cold("p", "fleet"),
        500.0
    );
}

#[test]
fn a_held_out_run_cannot_fit_after_its_start() {
    let mut text = String::from("[sim]\nfrom = \"2026-12-08T00:00:00-08:00\"\n");
    text.push_str("to = \"2026-12-10T12:00:00-08:00\"\nfit_to = \"2026-12-09T00:00:00-08:00\"\n");
    let error = crate::scenario::Scenario::parse(&text).unwrap_err();
    assert!(error.0.contains("held-out"), "{error}");
    // A calibration run may fit past its own start, and a held-out run up to its start.
    assert!(crate::scenario::Scenario::parse("").is_ok());
    let held = "[sim]\nfrom = \"2026-12-08T00:00:00-08:00\"\nto = \"2026-12-10T12:00:00-08:00\"\n";
    assert!(crate::scenario::Scenario::parse(held).is_ok());
}

#[test]
fn a_landing_in_the_same_millisecond_counts_before_its_event_is_handled() {
    use crate::state::{Landing, SimCommit};
    let commit = |n: u32, file: &str| SimCommit {
        id: CommitId(n),
        landing: Landing::Ticket {
            ticket: TicketId(n),
            replayed: false,
        },
        areas: Vec::new(),
        files: vec![file.to_owned()],
        defects: Vec::new(),
        at: SimTime(0),
    };
    let mut b = builds(true, 1.0);
    let mut staging = vec![commit(0, "docs/x.md")];
    b.sync(&staging);
    b.cache.record_run("f:one", CommitId(0));
    // Commit 1 touches `src`, which `f` and `p` read. Its `StagingMoved` has not been handled,
    // but a query that syncs first sees it.
    staging.push(commit(1, "src/a.rs"));
    assert!(
        b.cache.cached("f:one", CommitId(1)),
        "stale before the sync"
    );
    b.sync(&staging);
    assert!(!b.cache.cached("f:one", CommitId(1)));
    assert_eq!(b.behind("p", CommitId(0), CommitId(1)), 1);
    // A second sync adds nothing.
    b.sync(&staging);
    assert_eq!(b.cache.changed().len(), 2);
}
