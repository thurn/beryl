//! Scenario files: the baseline, overrides by dotted key, the change timeline and sweeps.

// The values compared are parsed from exact decimal literals, so equality is exact.
#![allow(clippy::float_cmp)]

mod common;

use ignite_sim::scenario::{Limit, Never, Report, Scenario, sweep};
use ignite_sim::time::SimTime;

#[test]
fn baseline_parses_and_every_knob_has_its_documented_default() {
    let baseline = Scenario::load(&common::baseline(), &[]).unwrap();
    // `[classify]` and `land.recheck_on_overlap` name the repository's paths and checks, so
    // their code defaults are empty; every other knob in the file equals the default.
    let mut without_classify = baseline.clone();
    without_classify.classify = Scenario::default().classify;
    without_classify.land.recheck_on_overlap = Vec::new();
    assert_eq!(without_classify, Scenario::default());
    assert_eq!(baseline.land.recheck_on_overlap, ["source:file-length"]);

    let d = Scenario::default();
    assert_eq!(d.sim.seeds, 5);
    assert_eq!(d.land.gate_seconds, 60.0);
    assert_eq!(d.land.gate_threshold, 2.85e-4);
    assert_eq!(d.land.report, Report::First);
    assert_eq!(d.tip.billions, 4600.0);
    assert_eq!(d.tip.claim_seconds, 60.0);
    assert_eq!(d.revert.stall_minutes, Limit::Value(120.0));
    assert_eq!(d.upkeep.freeze_after_hours, Limit::Value(6.0));
    assert_eq!(d.upkeep.justiciar_after_hours, Limit::Value(2.0));
    assert_eq!(d.upkeep.master_mover_after_minutes, Limit::Off(Never::Off));
    assert_eq!(
        d.window().unwrap(),
        (
            SimTime::parse("2026-12-03T08:00:00Z").unwrap(),
            SimTime::parse("2026-12-08T08:00:00Z").unwrap()
        )
    );

    let c = &baseline.classify;
    assert_eq!(c.not_product_labels.len(), 11);
    assert_eq!(c.not_product_label_prefixes, ["check:"]);
    assert_eq!(
        c.not_product_subjects,
        ["style", "test", "docs", "chore", "ci", "wip", "revert"]
    );
    assert_eq!(c.product_paths.len(), 3);
    assert_eq!(c.not_product_paths.len(), 1);
    assert!(!c.test_path_regex.is_empty());
}

#[test]
fn an_override_by_dotted_key_changes_only_that_knob() {
    let base = Scenario::load(&common::baseline(), &[]).unwrap();
    let changed = Scenario::load(&common::baseline(), &["land.report=all".to_owned()]).unwrap();
    assert_eq!(changed.land.report, Report::All);
    let mut restored = changed.clone();
    restored.land.report = base.land.report;
    assert_eq!(restored, base);

    let off = Scenario::load(
        &common::baseline(),
        &["upkeep.freeze_after_hours=off".to_owned()],
    )
    .unwrap();
    assert_eq!(off.upkeep.freeze_after_hours, Limit::Off(Never::Off));
}

#[test]
fn a_misspelt_knob_is_an_error() {
    let error = Scenario::load(&common::baseline(), &["land.reprot=all".to_owned()]).unwrap_err();
    assert!(error.0.contains("reprot"), "{error}");
}

#[test]
fn changes_apply_in_time_order() {
    let scenario = Scenario::parse(
        r#"
        [[change]]
        at = "2026-12-05T00:00:00-08:00"
        set = { "upkeep.freeze_after_hours" = 6 }
        [[change]]
        at = "2026-12-04T00:00:00-08:00"
        set = { "upkeep.freeze_after_hours" = "off", "tip.billions" = 1000 }
        "#,
    )
    .unwrap();
    let timeline = scenario.timeline().unwrap();
    assert_eq!(timeline.iter().map(|(_, i)| *i).collect::<Vec<_>>(), [1, 0]);
    let first = scenario.with_change(1).unwrap();
    assert_eq!(first.upkeep.freeze_after_hours, Limit::Off(Never::Off));
    assert_eq!(first.tip.billions, 1000.0);
    let second = first.with_change(0).unwrap();
    assert_eq!(second.upkeep.freeze_after_hours, Limit::Value(6.0));
    assert_eq!(second.tip.billions, 1000.0);
}

#[test]
fn a_two_axis_sweep_yields_the_product_of_its_values() {
    let path = common::temp_path("sweep.toml");
    let base = common::baseline();
    std::fs::write(
        &path,
        format!(
            "base = {:?}\n\
             [[axis]]\nkey = \"upkeep.freeze_after_hours\"\nvalues = [1, 6, \"off\"]\n\
             [[axis]]\nkey = \"land.report\"\nvalues = [\"first\", \"all\"]\n",
            base.display().to_string()
        ),
    )
    .unwrap();
    let points = sweep(&path).unwrap();
    let names: Vec<&str> = points.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "upkeep.freeze_after_hours=1 land.report=\"first\"",
            "upkeep.freeze_after_hours=1 land.report=\"all\"",
            "upkeep.freeze_after_hours=6 land.report=\"first\"",
            "upkeep.freeze_after_hours=6 land.report=\"all\"",
            "upkeep.freeze_after_hours=\"off\" land.report=\"first\"",
            "upkeep.freeze_after_hours=\"off\" land.report=\"all\"",
        ]
    );
    assert_eq!(
        points[3].scenario.upkeep.freeze_after_hours,
        Limit::Value(6.0)
    );
    assert_eq!(points[3].scenario.land.report, Report::All);
    assert_eq!(
        points[4].scenario.upkeep.freeze_after_hours,
        Limit::Off(Never::Off)
    );
}

#[test]
fn a_freeze_after_zero_or_fewer_hours_is_rejected() {
    for bad in ["0", "-1.5"] {
        let err = Scenario::parse(&format!("[upkeep]\nfreeze_after_hours = {bad}")).unwrap_err();
        assert!(err.to_string().contains("freeze_after_hours"), "{err}");
    }
    assert!(Scenario::parse("[upkeep]\nfreeze_after_hours = \"off\"").is_ok());
}
