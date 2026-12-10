//! The tip budget's split of a round's checks.

use std::collections::BTreeMap;

use ignite_core::gate::History;
use ignite_core::ids::TicketId;
use ignite_core::score::{AreaRecord, Cost};

use super::*;

fn tip_check(name: &str) -> TipCheck {
    let check = CheckName::new(name).unwrap();
    TipCheck {
        key: ResultKey {
            check: check.clone(),
            hash: ignite_core::ids::InputHash::new("a".repeat(64)).unwrap(),
            platform: None,
        },
        family: check.family().to_owned(),
        check,
        inputs: Vec::new().into(),
        runnable: true,
        reuse: true,
        machine_relative: false,
        kind: crate::tip::TipCheckKind::Other,
    }
}

fn scored(name: &str, failures: u32, cost: f64) -> GateCheck {
    GateCheck {
        family_startup: ignite_core::score::Cost::Billions(0.0),
        check: CheckName::new(name).unwrap(),
        always: false,
        edited: false,
        inputs_changed: false,
        digest_changed: false,
        cached: false,
        history: Some(History {
            areas: BTreeMap::from([("kernel".to_owned(), AreaRecord { runs: 20, failures })]),
            median_cost: Cost::Billions(cost),
        }),
        family_rate: 0.01,
        family_median_cost: Cost::Billions(1.0),
        needs: vec!["rust-tests".to_owned()],
        group: None,
        regression: None,
        held: false,
    }
}

/// The likeliest checks fill the 300 s budget, a check with an open regression runs before
/// `master` whatever the budget, and the rest wait until after it moves.
#[test]
fn the_best_checks_fill_the_budget_and_an_open_regression_is_forced() {
    let checks: Vec<TipCheck> = ["unit:a", "unit:b", "unit:c", "unit:d"]
        .into_iter()
        .map(tip_check)
        .collect();
    let to_run: Vec<&TipCheck> = checks.iter().collect();
    let mut broken = scored("unit:d", 0, 50.0);
    broken.regression = Some(TicketId::new("Tabc1").unwrap());
    let records = [
        scored("unit:a", 9, 100.0),
        scored("unit:b", 5, 100.0),
        scored("unit:c", 1, 100.0),
        broken,
    ];
    // 200 s at one billion a second: two of the three scored checks fit.
    let budget = Budget {
        threshold: 0.0,
        seconds: 200.0,
        rate: 1.0,
    };
    let split = split_by(
        &to_run,
        &[],
        &["kernel".to_owned()],
        &records,
        &budget,
        &HashSet::new(),
        &HashSet::new(),
    );

    let names =
        |list: &[&TipCheck]| -> Vec<String> { list.iter().map(|c| c.check.to_string()).collect() };
    assert_eq!(names(&split.within), ["unit:a", "unit:b", "unit:d"]);
    assert_eq!(names(&split.after), ["unit:c"]);
    assert!(split.is_after(&checks[2]) && !split.is_after(&checks[0]));
    let figures = split.budget.unwrap();
    assert_eq!((figures.within, figures.forced, figures.after), (2, 1, 1));
    assert!((figures.within_billions - 200.0).abs() < 1e-9);
    assert!((figures.forced_billions - 50.0).abs() < 1e-9);
    assert!((figures.after_billions - 100.0).abs() < 1e-9);
}

#[test]
fn twenty_thousand_platform_checks_share_the_budget_with_portable_checks() {
    let mut checks: Vec<_> = (0..20_000)
        .map(|index| {
            let mut check = tip_check(&format!("native:{index:05}"));
            check.key.platform = Some(ignite_core::config::Os::Windows);
            check
        })
        .collect();
    checks.push(tip_check("portable:a"));
    let mut records: Vec<_> = checks
        .iter()
        .map(|check| scored(check.check.as_str(), 1, 1.0))
        .collect();
    records[0].regression = Some(TicketId::new("Tabc1").unwrap());
    records
        .last_mut()
        .unwrap()
        .history
        .as_mut()
        .unwrap()
        .areas
        .get_mut("kernel")
        .unwrap()
        .failures = 9;
    let recheck = &checks[1..2];
    let to_run: Vec<_> = checks
        .iter()
        .filter(|check| check.key != recheck[0].key)
        .collect();
    let budget = Budget {
        threshold: 0.0,
        seconds: 300.0,
        rate: 1.0,
    };

    let split = split_by(
        &to_run,
        &[&recheck[0]],
        &["kernel".to_owned()],
        &records,
        &budget,
        &HashSet::new(),
        &HashSet::new(),
    );
    let figures = split.budget.as_ref().unwrap();

    assert_eq!(figures.forced, 2);
    assert_eq!(figures.within, 300);
    assert!((figures.within_billions - 300.0).abs() < 1e-9);
    assert_eq!(figures.after, 19_699);
    assert_eq!(split.recheck, [&checks[1]]);
    assert!(split.within.contains(&&checks[0]));
    assert!(split.within.contains(&checks.last().unwrap()));
}

#[test]
fn a_check_without_a_record_runs_before_master() {
    let checks = [tip_check("unit:new")];
    let to_run: Vec<&TipCheck> = checks.iter().collect();
    let budget = Budget {
        threshold: 0.0,
        seconds: 0.001,
        rate: 1.0,
    };
    let split = split_by(
        &to_run,
        &[],
        &[],
        &[],
        &budget,
        &HashSet::new(),
        &HashSet::new(),
    );
    assert_eq!(split.within.len(), 1);
    assert!(split.after.is_empty());
}

/// Two machines, or one machine on two days, convert `[tip] seconds` at different rates,
/// and so selected different checks for the same tip. With `[tip] billions` they select
/// the same ones, and a check that a failed round carried runs whatever the budget.
#[test]
fn a_fixed_budget_selects_the_same_checks_at_any_rate() {
    let checks: Vec<TipCheck> = ["unit:a", "unit:b", "unit:c", "unit:d"]
        .into_iter()
        .map(tip_check)
        .collect();
    let to_run: Vec<&TipCheck> = checks.iter().collect();
    let records = [
        scored("unit:a", 9, 100.0),
        scored("unit:b", 5, 100.0),
        scored("unit:c", 1, 100.0),
        scored("unit:d", 0, 100.0),
    ];
    let tip = ignite_core::config::Tip {
        billions: Some(200.0),
        ..ignite_core::config::Tip::default()
    };
    let carried = HashSet::from([CheckName::new("unit:d").unwrap()]);
    let select = |rate: f64| {
        let budget = Budget {
            threshold: 0.0,
            seconds: tip.budget_billions(rate) / rate,
            rate,
        };
        let split = split_by(
            &to_run,
            &[],
            &["kernel".to_owned()],
            &records,
            &budget,
            &HashSet::new(),
            &carried,
        );
        let mut within: Vec<String> = split.within.iter().map(|c| c.check.to_string()).collect();
        within.sort();
        (within, split.budget.unwrap().carried)
    };

    let quiet = select(39.5);
    assert_eq!(quiet, select(15.3));
    assert_eq!(quiet.0, ["unit:a", "unit:b", "unit:d"]);
    assert_eq!(quiet.1, 1);
}
