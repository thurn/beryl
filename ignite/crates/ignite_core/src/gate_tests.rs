use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::score::BILLIONS_PER_CPU_SECOND;

const AREA: &str = "rules";

/// A budget of `billions` billion instructions: that many seconds at one billion a second.
fn gate(threshold: f64, billions: f64) -> Budget {
    Budget {
        threshold,
        seconds: billions,
        rate: 1.0,
    }
}

fn name(check: &str) -> CheckName {
    CheckName::new(check).unwrap()
}

/// A check with `failures` in `runs` after changes to [`AREA`], costing `cost` billions.
fn check(check: &str, failures: u32, runs: u32, family_rate: f64, cost: f64) -> GateCheck {
    GateCheck {
        last_result: None,
        check: name(check),
        always: false,
        edited: false,
        inputs_changed: false,
        digest_changed: false,
        cached: false,
        history: Some(History {
            areas: BTreeMap::from([(AREA.to_owned(), AreaRecord { runs, failures })]),
            median_cost: Cost::Billions(cost),
        }),
        family_rate,
        family_median_cost: Cost::Billions(1.0),
        family_startup: Cost::Billions(0.0),
        needs: Vec::new(),
        group: None,
        regression: None,
        held: false,
    }
}

/// A check that fails half the time after changes to [`AREA`].
fn likely(check_name: &str, cost: f64) -> GateCheck {
    check(check_name, 50, 80, 0.5, cost)
}

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

fn unbuilt(product: &str) -> BTreeSet<String> {
    BTreeSet::from([product.to_owned()])
}

fn plan_for(checks: &[GateCheck], unbuilt: &BTreeSet<String>, gate: &Budget) -> GatePlan {
    plan_landing(checks, unbuilt, None, gate)
}

fn plan_landing(
    checks: &[GateCheck],
    unbuilt: &BTreeSet<String>,
    landing: Option<&TicketId>,
    gate: &Budget,
) -> GatePlan {
    let areas = [AREA.to_owned()];
    let paid = BTreeSet::new();
    let input = GateInput {
        areas: &areas,
        checks,
        unbuilt,
        landing,
        deleted_inputs: &BTreeSet::new(),
        recent_product_catches: &[],
        paid: &paid,
        billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
    };
    plan(&input, gate)
}

fn names(planned: &[Planned]) -> Vec<&str> {
    planned
        .iter()
        .map(|planned| planned.check.as_str())
        .collect()
}

fn left_names(left: &[Left]) -> Vec<&str> {
    left.iter().map(|left| left.check.as_str()).collect()
}

#[test]
fn a_deleted_input_forces_a_fresh_run_even_with_a_cold_product() {
    let mut deleted = check("unit:deleted", 0, 50, 0.0, 100.0);
    deleted.cached = true;
    deleted.needs.push("deps".to_owned());
    let ordinary = likely("unit:ordinary", 100.0);

    let deleted_inputs = BTreeSet::from([deleted.check.clone()]);
    let plan = plan(
        &GateInput {
            areas: &[AREA.to_owned()],
            checks: &[deleted, ordinary],
            unbuilt: &unbuilt("deps"),
            landing: None,
            deleted_inputs: &deleted_inputs,
            recent_product_catches: &[],
            paid: &BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        &gate(0.001, 0.01),
    );

    assert_eq!(names(&plan.run), ["unit:deleted"]);
    assert_eq!(plan.run[0].why, Why::DeletedInput);
    assert!(plan.cached.is_empty());
    assert_eq!(left_names(&plan.past_budget), ["unit:ordinary"]);
}

#[test]
fn a_deleted_input_does_not_force_a_check_with_an_open_regression() {
    let mut broken = check("unit:deleted", 0, 50, 0.0, 100.0);
    broken.regression = Some(TicketId::new("reg.1").unwrap());
    let deleted_inputs = BTreeSet::from([broken.check.clone()]);
    let plan = plan(
        &GateInput {
            areas: &[AREA.to_owned()],
            checks: &[broken],
            unbuilt: &none(),
            landing: Some(&TicketId::new("other.1").unwrap()),
            deleted_inputs: &deleted_inputs,
            recent_product_catches: &[],
            paid: &BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        &gate(0.001, 10.0),
    );

    assert!(plan.run.is_empty());
    assert_eq!(plan.known_failing.len(), 1);
    assert_eq!(plan.known_failing[0].0.as_str(), "unit:deleted");
}

/// The two checks of the worked example under "Scores" in `docs/ignite.md`.
#[test]
fn worked_example() {
    let aura = check("script:aura/enters-attached/you", 9, 74, 0.02, 0.8);
    let replay = check("rust:session::replay::all", 1, 310, 0.01, 5.0);

    let plan = plan_for(&[replay, aura], &none(), &gate(0.004, 400.0));

    assert_eq!(names(&plan.run), ["script:aura/enters-attached/you"]);
    assert!((plan.run[0].score.unwrap() - 0.125).abs() < 1e-12);
    // A chance of 0.0036 over 5 billion, with no build charged: still below the threshold.
    assert_eq!(left_names(&plan.tip), ["rust:session::replay::all"]);
    assert!(((plan.tip[0].score * 10_000.0).round() - 7.0).abs() < 1e-9);
    assert!(plan.past_budget.is_empty());
}

#[test]
fn the_budget_defers_scored_checks_but_never_the_always_set_or_edited_checks() {
    let mut clippy = likely("clippy:workspace", 1000.0);
    clippy.always = true;
    let mut edited = check("rust:rules::tests::new", 0, 500, 0.0, 600.0);
    edited.edited = true;
    let checks = [
        clippy,
        edited,
        likely("script:a", 150.0),
        likely("script:b", 150.0),
        likely("script:c", 150.0),
    ];

    let plan = plan_for(&checks, &none(), &gate(0.0001, 400.0));

    assert_eq!(
        names(&plan.run),
        [
            "clippy:workspace",
            "rust:rules::tests::new",
            "script:a",
            "script:b"
        ]
    );
    assert_eq!(plan.run[0].why, Why::Always);
    assert_eq!(plan.run[1].why, Why::Edited);
    assert_eq!(left_names(&plan.past_budget), ["script:c"]);
    assert!((plan.scored_cost - 300.0).abs() < 1e-9);
    assert!((plan.forced_cost - 1600.0).abs() < 1e-9);
}

/// A gate whose candidates cost three budgets runs the best-scored third.
#[test]
fn candidates_costing_three_budgets_run_the_best_third() {
    // Nine checks of 100 billion each; the earlier in the alphabet, the likelier to fail.
    let checks: Vec<GateCheck> = (0..9)
        .map(|i| check(&format!("script:c{i}"), 9 - i, 20, 0.01, 100.0))
        .collect();

    let plan = plan_for(&checks, &none(), &gate(0.0001, 300.0));

    assert_eq!(names(&plan.run), ["script:c0", "script:c1", "script:c2"]);
    assert_eq!(plan.past_budget.len(), 6);
    assert_eq!(plan.past_budget[0].check.as_str(), "script:c3");
    assert!((plan.scored_cost - 300.0).abs() < 1e-9);
    assert!((cost_of(&plan.past_budget) - 600.0).abs() < 1e-9);
}

#[test]
fn a_check_needing_a_product_the_tree_never_built_is_left_to_the_tip() {
    let mut cold = likely("rust:a", 1.0);
    cold.needs = vec!["rust-tests".to_owned()];
    let warm = likely("script:b", 1.0);

    let plan = plan_for(
        &[cold.clone(), warm],
        &unbuilt("rust-tests"),
        &gate(0.004, 400.0),
    );

    assert_eq!(names(&plan.run), ["script:b"]);
    assert_eq!(left_names(&plan.cold), ["rust:a"]);
    assert!((plan.scored_cost - 1.0).abs() < 1e-9);

    // Once the tree has built it, an incremental rebuild is simply done, and nothing is charged
    // for it.
    let plan = plan_for(&[cold], &none(), &gate(0.004, 400.0));
    assert_eq!(names(&plan.run), ["rust:a"]);
    assert!((plan.scored_cost - 1.0).abs() < 1e-9);
}

#[test]
fn a_product_an_always_check_needs_is_built_for_it_and_warm_for_the_rest() {
    let mut clippy = likely("clippy:workspace", 1.0);
    clippy.always = true;
    clippy.needs = vec!["rust-tests".to_owned()];
    let mut test = check("rust:b", 0, 0, 0.04, 1.0);
    test.needs = vec!["rust-tests".to_owned()];

    let plan = plan_for(
        &[test.clone(), clippy],
        &unbuilt("rust-tests"),
        &gate(0.004, 400.0),
    );
    assert_eq!(names(&plan.run), ["clippy:workspace", "rust:b"]);
    assert!((plan.forced_cost - 1.0).abs() < 1e-9);
    assert!((plan.scored_cost - 1.0).abs() < 1e-9);

    // An edited check that needs it is built too; without one, the product stays cold.
    let mut edited = check("rust:edited", 0, 10, 0.0, 1.0);
    edited.edited = true;
    edited.needs = vec!["rust-tests".to_owned()];
    let plan = plan_for(
        &[test.clone(), edited],
        &unbuilt("rust-tests"),
        &gate(0.004, 400.0),
    );
    assert_eq!(names(&plan.run), ["rust:edited", "rust:b"]);
    let plan = plan_for(&[test], &unbuilt("rust-tests"), &gate(0.004, 400.0));
    assert_eq!(left_names(&plan.cold), ["rust:b"]);
}

#[test]
fn grouped_checks_are_scored_on_their_summed_cost_and_kept_together() {
    let grouped = |check_name: &str| {
        let mut check = check(check_name, 0, 0, 0.04, 6.0);
        check.group = Some("g1".to_owned());
        check
    };
    // Alone each scores 0.04 / 6, above the threshold; together 0.04 / 12, below it.
    let checks = [grouped("shots:a"), grouped("shots:b")];
    let plan = plan_for(&checks, &none(), &gate(0.005, 400.0));
    assert!(plan.run.is_empty());
    assert_eq!(left_names(&plan.tip), ["shots:a", "shots:b"]);

    // Above the threshold, they are chosen together, or deferred together when the pair does
    // not fit within the budget.
    let plan = plan_for(&checks, &none(), &gate(0.001, 400.0));
    assert_eq!(names(&plan.run), ["shots:a", "shots:b"]);
    let plan = plan_for(&checks, &none(), &gate(0.001, 10.0));
    assert!(plan.run.is_empty());
    assert_eq!(left_names(&plan.past_budget), ["shots:a", "shots:b"]);
}

#[test]
fn the_same_inputs_give_the_same_plan_in_any_order() {
    let mut checks = vec![
        likely("script:a", 2.0),
        likely("script:b", 2.0),
        check("script:c", 1, 40, 0.01, 3.0),
        check("rust:d", 0, 100, 0.001, 50.0),
        likely("script:e", 200.0),
    ];
    checks[3].needs = vec!["rust-tests".to_owned()];
    checks[4].group = Some("g".to_owned());
    let missing = unbuilt("rust-tests");
    let gate = gate(0.001, 100.0);

    let forward = plan_for(&checks, &missing, &gate);
    checks.reverse();
    assert_eq!(plan_for(&checks, &missing, &gate), forward);
    checks.swap(0, 3);
    assert_eq!(plan_for(&checks, &missing, &gate), forward);
    // Equal scores are chosen in name order.
    assert_eq!(names(&forward.run)[..2], ["script:a", "script:b"]);
}

#[test]
fn a_check_never_run_is_certain_to_fail_at_its_family_median_cost() {
    let mut new = check("rust:new", 0, 0, 0.0, 0.0);
    new.history = None;
    new.family_median_cost = Cost::Billions(4.0);
    let checks = [likely("rust:old", 1.0), new];

    let plan = plan_for(&checks, &none(), &gate(0.004, 400.0));

    assert_eq!(names(&plan.run), ["rust:old", "rust:new"]);
    assert!((plan.run[1].score.unwrap() - 0.25).abs() < 1e-12);
}

#[test]
fn a_cost_in_cpu_seconds_converts_for_the_budget() {
    let mut windows = likely("rust:measured-on-windows", 0.0);
    windows.history.as_mut().unwrap().median_cost = Cost::CpuSeconds(10.0);
    let plan = plan_for(&[windows.clone()], &none(), &gate(0.0001, 400.0));
    assert!((plan.scored_cost - 170.0).abs() < 1e-9);
    let plan = plan_for(&[windows], &none(), &gate(0.0001, 100.0));
    assert_eq!(left_names(&plan.past_budget), ["rust:measured-on-windows"]);
}

#[test]
fn a_cached_check_is_answered_from_the_cache_without_spending_the_budget() {
    let mut cached = likely("script:cached", 300.0);
    cached.cached = true;
    let checks = [cached, likely("script:fresh", 200.0)];

    let plan = plan_for(&checks, &none(), &gate(0.0001, 250.0));

    assert_eq!(names(&plan.cached), ["script:cached"]);
    assert_eq!(names(&plan.run), ["script:fresh"]);
    assert!((plan.scored_cost - 200.0).abs() < 1e-9);
}

#[test]
fn a_cached_result_is_used_after_the_budget_is_spent() {
    let mut cached = likely("script:cached", 900.0);
    cached.cached = true;
    let checks = [likely("script:a", 100.0), likely("script:b", 400.0), cached];

    let plan = plan_for(&checks, &none(), &gate(0.0001, 150.0));

    assert_eq!(names(&plan.run), ["script:a"]);
    assert_eq!(names(&plan.cached), ["script:cached"]);
    assert_eq!(left_names(&plan.past_budget), ["script:b"]);
}

#[test]
fn a_check_with_an_open_regression_is_left_out_unless_its_fix_is_landing() {
    let ticket = TicketId::new("Thrh4.90").unwrap();
    let mut broken = likely("script:broken", 1.0);
    broken.regression = Some(ticket.clone());
    let checks = [broken];

    let plan = plan_for(&checks, &none(), &gate(0.004, 400.0));
    assert!(plan.run.is_empty() && plan.tip.is_empty());
    assert_eq!(
        plan.known_failing,
        [(name("script:broken"), ticket.clone())]
    );

    let plan = plan_landing(&checks, &none(), Some(&ticket), &gate(0.004, 0.0));
    assert_eq!(names(&plan.run), ["script:broken"]);
    assert_eq!(plan.run[0].why, Why::Fixes);
    assert!(plan.known_failing.is_empty());
}

/// On 2026-11-19 a check of the always set that an earlier landing broke refused every landing
/// that touched its inputs. A check of the always set that already fails at the tip is known to
/// fail like any other, and still runs for the ticket that fixes it.
#[test]
fn an_always_check_with_an_open_regression_is_known_to_fail() {
    let ticket = TicketId::new("Thrh4.91").unwrap();
    let mut broken = likely("source:broken", 1.0);
    broken.always = true;
    broken.regression = Some(ticket.clone());
    let checks = [broken];

    let plan = plan_for(&checks, &none(), &gate(0.004, 400.0));
    assert!(plan.run.is_empty());
    assert_eq!(
        plan.known_failing,
        [(name("source:broken"), ticket.clone())]
    );

    let plan = plan_landing(&checks, &none(), Some(&ticket), &gate(0.004, 0.0));
    assert_eq!(names(&plan.run), ["source:broken"]);
    assert_eq!(plan.run[0].why, Why::Always);
    assert!(plan.known_failing.is_empty());
}

/// A family whose checks each cost 1 billion and whose command costs 10 to start.
fn started(check_name: &str) -> GateCheck {
    GateCheck {
        family_startup: Cost::Billions(10.0),
        ..likely(check_name, 1.0)
    }
}

/// b3d-interface checks recorded 0.7 CPU seconds each when run 50 to a command, most of it the
/// command's start-up, so a budget took a few of them for what all 50 cost. The start-up is now
/// charged once for the family, and each check costs what it adds.
#[test]
fn a_family_pays_its_start_up_once() {
    let checks: Vec<GateCheck> = (0..5).map(|i| started(&format!("tests:c{i}"))).collect();
    let plan = plan_for(&checks, &none(), &gate(0.0, 15.0));
    assert_eq!(plan.run.len(), 5, "{plan:?}");
    assert!(
        (plan.scored_cost - 15.0).abs() < 1e-9,
        "{}",
        plan.scored_cost
    );
    assert!(plan.run.iter().all(|p| (p.cost - 1.0).abs() < 1e-9));

    // The start-up alone does not fit, so no check of the family runs.
    let plan = plan_for(&checks, &none(), &gate(0.0, 10.5));
    assert!(plan.run.is_empty(), "{plan:?}");
    assert_eq!(plan.past_budget.len(), 5);
}

#[test]
fn a_family_started_by_a_check_that_must_run_charges_the_budget_nothing_more() {
    let mut checks: Vec<GateCheck> = (0..3).map(|i| started(&format!("tests:c{i}"))).collect();
    checks[0].always = true;
    let plan = plan_for(&checks, &none(), &gate(0.0, 2.0));
    assert_eq!(plan.run.len(), 3, "{plan:?}");
    assert!((plan.forced_cost - 11.0).abs() < 1e-9);
    assert!((plan.scored_cost - 2.0).abs() < 1e-9);
}

/// A check recorded as free whose family has not started yet cost its start-up, which used to
/// leave the selection looping once the budget was spent.
#[test]
fn a_free_check_that_would_start_a_family_is_left_once_the_budget_is_spent() {
    let free = GateCheck {
        family_startup: Cost::Billions(10.0),
        ..likely("other:free", 0.0)
    };
    let checks = vec![likely("tests:a", 5.0), free];
    // The free check scores best, and its start-up does not fit, which spends the budget.
    let plan = plan_for(&checks, &none(), &gate(0.0, 6.0));
    assert!(plan.run.is_empty(), "{plan:?}");
    assert_eq!(plan.past_budget.len(), 2);
}

/// A second gate of an unchanged change finds what the first chose cached. Those checks still
/// count against the budget, with their family's start-up, so it runs nothing new; without
/// them it would spend a second budget on the next checks.
#[test]
fn checks_an_earlier_gate_of_the_change_chose_still_count_when_cached() {
    let mut checks: Vec<GateCheck> = (0..6u32)
        .map(|i| GateCheck {
            family_startup: Cost::Billions(1.0),
            ..check(&format!("tests:c{i}"), 10 - i, 20, 0.1, 3.0)
        })
        .collect();
    let first = plan_for(&checks, &none(), &gate(0.0, 10.0));
    assert_eq!(names(&first.run), ["tests:c0", "tests:c1", "tests:c2"]);
    for check in &mut checks[..3] {
        check.cached = true;
    }
    let areas = [AREA.to_owned()];
    let paid: BTreeSet<CheckName> = first.run.iter().map(|p| p.check.clone()).collect();
    let unbuilt = none();
    let input = GateInput {
        areas: &areas,
        checks: &checks,
        unbuilt: &unbuilt,
        landing: None,
        deleted_inputs: &BTreeSet::new(),
        recent_product_catches: &[],
        paid: &paid,
        billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
    };
    let second = plan(&input, &gate(0.0, 10.0));
    assert!(second.run.is_empty(), "{second:?}");
    assert_eq!(second.cached.len(), 3);
    assert!(
        (second.paid_cost - 10.0).abs() < 1e-9,
        "{}",
        second.paid_cost
    );

    let unpaid = plan_for(&checks, &none(), &gate(0.0, 10.0));
    assert_eq!(names(&unpaid.run), ["tests:c3", "tests:c4", "tests:c5"]);
}

/// Checks an earlier gate chose count against the budget without being refused, so they can
/// take the spending past it, as when the hub's costs rose between `ignite check` and `ignite
/// land`. A cached check that adds nothing must still be answered from the cache then. It used
/// to fail the budget test without leaving the candidates, so the selection chose it again
/// forever and the gate's verb process spun until it was killed.
#[test]
fn a_cached_check_is_answered_when_earlier_charges_passed_the_budget() {
    // Chosen first, by name among equal scores, it charges its family's start-up of 20.
    let paid_check = GateCheck {
        cached: true,
        family_startup: Cost::Billions(20.0),
        ..likely("a:paid", 1.0)
    };
    let free = GateCheck {
        cached: true,
        ..likely("tests:free", 1.0)
    };
    let checks = vec![paid_check, free, likely("tests:new", 1.0)];
    let areas = [AREA.to_owned()];
    let paid = BTreeSet::from([name("a:paid")]);
    let unbuilt = none();
    let input = GateInput {
        areas: &areas,
        checks: &checks,
        unbuilt: &unbuilt,
        landing: None,
        deleted_inputs: &BTreeSet::new(),
        recent_product_catches: &[],
        paid: &paid,
        billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
    };
    let plan = plan(&input, &gate(0.0, 10.0));
    assert_eq!(names(&plan.cached), ["a:paid", "tests:free"], "{plan:?}");
    assert!(plan.run.is_empty(), "{plan:?}");
    assert_eq!(left_names(&plan.past_budget), ["tests:new"]);
}

#[test]
fn one_check_of_each_recent_close_runs_and_the_rest_are_scored() {
    // Each close stamped checks that failed on the same first bad commit, such as one
    // interface story at several phone layouts.
    let edited = GateCheck {
        edited: true,
        ..check("ui:edited", 0, 50, 0.0, 5.0)
    };
    let cached = GateCheck {
        cached: true,
        ..check("ui:cached", 0, 50, 0.0, 50.0)
    };
    let checks = [
        check("ui:phone-a", 0, 50, 0.0, 30.0),
        check("ui:phone-b", 0, 50, 0.0, 10.0),
        check("ui:phone-c", 0, 50, 0.0, 20.0),
        check("ui:phone-d", 0, 50, 0.0, 1.0),
        edited,
        cached,
    ];
    let set = |members: &[&str]| members.iter().map(|m| name(m)).collect::<BTreeSet<_>>();
    let closes = [
        // The cheapest member runs.
        set(&["ui:phone-a", "ui:phone-b", "ui:phone-c"]),
        // A member the change edits already runs, so nothing more does.
        set(&["ui:phone-c", "ui:edited"]),
        // A cached member costs nothing, so it is answered from the cache.
        set(&["ui:cached", "ui:phone-d"]),
        // A member another close chose already runs.
        set(&["ui:phone-a", "ui:phone-b"]),
        // A close none of whose checks this change lists needs none.
        set(&["ui:gone"]),
    ];
    let plan = plan(
        &GateInput {
            areas: &[AREA.to_owned()],
            checks: &checks,
            unbuilt: &none(),
            landing: None,
            deleted_inputs: &BTreeSet::new(),
            recent_product_catches: &closes,
            paid: &BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        // Enough budget for the chosen catch, ui:phone-b.
        &gate(0.5, 10.0),
    );

    assert_eq!(names(&plan.run), ["ui:edited", "ui:phone-b"]);
    assert_eq!(plan.run[1].why, Why::RecentProductCatch);
    assert_eq!(names(&plan.cached), ["ui:cached"]);
    assert_eq!(plan.cached[0].why, Why::RecentProductCatch);
    assert_eq!(
        left_names(&plan.tip),
        ["ui:phone-a", "ui:phone-c", "ui:phone-d"]
    );
}

/// Recent catches that run spend at most one budget between them, cheapest first, as when a
/// change to one card met four catalog-wide card tests that had each caught a product bug. A
/// cached catch costs nothing and is answered from the cache whatever the budget.
#[test]
fn recent_catches_run_cheapest_first_within_one_budget() {
    let cached = GateCheck {
        cached: true,
        ..check("cards:cached", 0, 50, 0.0, 500.0)
    };
    let checks = [
        check("cards:mutants", 0, 50, 0.0, 1100.0),
        check("cards:abilities", 0, 50, 0.0, 385.0),
        check("cards:derived", 0, 50, 0.0, 330.0),
        check("cards:props", 0, 50, 0.0, 190.0),
        cached,
    ];
    let closes: Vec<BTreeSet<CheckName>> = checks
        .iter()
        .map(|check| BTreeSet::from([check.check.clone()]))
        .collect();
    let plan = plan(
        &GateInput {
            areas: &[AREA.to_owned()],
            checks: &checks,
            unbuilt: &none(),
            landing: None,
            deleted_inputs: &BTreeSet::new(),
            recent_product_catches: &closes,
            paid: &BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        &gate(0.5, 800.0),
    );

    assert_eq!(
        names(&plan.run),
        ["cards:derived", "cards:props"],
        "{plan:?}"
    );
    assert!(
        plan.run
            .iter()
            .all(|run| run.why == Why::RecentProductCatch)
    );
    assert_eq!(names(&plan.cached), ["cards:cached"]);
    assert!((plan.forced_cost - 520.0).abs() < 1e-9, "{plan:?}");
    // Past the budget they are scored like any other check, and their clean records leave
    // them to tip verification.
    assert_eq!(left_names(&plan.tip), ["cards:abilities", "cards:mutants"]);
}

/// A random scenario with a clean record scores below the threshold. When the change touches
/// an input of its own, such as a card file it draws, its family runs it in the gate anyway,
/// outside the budget; the same check with its own inputs untouched is left to the tip.
#[test]
fn a_clean_check_whose_own_inputs_changed_runs_and_an_unchanged_one_does_not() {
    let clean = |changed: bool| GateCheck {
        inputs_changed: changed,
        ..check("oracle:Generated/Generated+27/xmage", 0, 85, 0.001, 1.2)
    };
    let threshold = gate(0.000_285, 0.0);

    let changed = plan_for(&[clean(true)], &none(), &threshold);
    assert_eq!(names(&changed.run), ["oracle:Generated/Generated+27/xmage"]);
    assert_eq!(changed.run[0].why, Why::InputsChanged);
    assert!(changed.tip.is_empty(), "{changed:?}");

    let unchanged = plan_for(&[clean(false)], &none(), &threshold);
    assert!(unchanged.run.is_empty(), "{unchanged:?}");
    assert_eq!(
        left_names(&unchanged.tip),
        ["oracle:Generated/Generated+27/xmage"]
    );
}

/// A check with an open regression ticket stays known to fail when its own inputs change: the
/// tip already fails it, and its regression ticket answers for it.
#[test]
fn a_changed_own_input_does_not_force_a_check_with_an_open_regression() {
    let broken = GateCheck {
        inputs_changed: true,
        regression: Some(TicketId::new("reg.1").unwrap()),
        ..check("oracle:Generated/Generated+27/xmage", 0, 85, 0.001, 1.2)
    };
    let plan = plan_for(&[broken], &none(), &gate(0.000_285, 10.0));
    assert!(plan.run.is_empty(), "{plan:?}");
    assert_eq!(plan.known_failing.len(), 1);
}

#[test]
fn a_changed_digest_runs_with_zero_history_and_budget_while_unchanged_stays_scored() {
    let make = |name: &str, changed: bool| GateCheck {
        history: None,
        digest_changed: changed,
        ..check(name, 0, 0, 0.001, 1.0)
    };
    let budget = gate(0.5, 0.0);
    let plan = plan_for(
        &[make("ui:scene-a", true), make("ui:scene-b", false)],
        &none(),
        &budget,
    );
    assert_eq!(names(&plan.run), ["ui:scene-a"]);
    assert_eq!(plan.run[0].why, Why::DigestChanged);
    assert_eq!(left_names(&plan.past_budget), ["ui:scene-b"]);
}

/// A family whose `stage` keeps it out of the gate, such as one whose checks wait on a single
/// benchmark virtual machine, is never chosen by score or as a recent product catch, however
/// likely it is to fail and however much budget is left. A reason that forces one of its checks,
/// such as an edit to the check's own file or the landing of its regression's fix, still runs it.
#[test]
fn a_held_check_is_left_to_the_next_stage_unless_something_forces_it() {
    let held = |check: GateCheck| GateCheck {
        held: true,
        ..check
    };
    let fix = TicketId::new("reg.1").unwrap();
    let checks = [
        held(likely("bench:likely", 1.0)),
        held(likely("bench:recent", 1.0)),
        held(GateCheck {
            edited: true,
            ..likely("bench:edited", 1.0)
        }),
        held(GateCheck {
            regression: Some(fix.clone()),
            ..likely("bench:fixed", 1.0)
        }),
        likely("unit:ordinary", 1.0),
    ];
    let closes = [BTreeSet::from([name("bench:recent")])];
    let plan = plan(
        &GateInput {
            areas: &[AREA.to_owned()],
            checks: &checks,
            unbuilt: &none(),
            landing: Some(&fix),
            deleted_inputs: &BTreeSet::new(),
            recent_product_catches: &closes,
            paid: &BTreeSet::new(),
            billions_per_cpu_second: BILLIONS_PER_CPU_SECOND,
        },
        &gate(0.001, 1000.0),
    );

    assert_eq!(
        names(&plan.run),
        ["bench:edited", "bench:fixed", "unit:ordinary"]
    );
    assert_eq!(left_names(&plan.held), ["bench:likely", "bench:recent"]);
    assert!(plan.tip.is_empty() && plan.past_budget.is_empty());
}
