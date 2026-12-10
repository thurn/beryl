//! A machine-relative family whose listing cannot measure this machine (it prints no calibration
//! digest) is left to tip verification by a landing that edits none of the family's own files,
//! instead of refusing every landing on the machine (see `unmeasured.rs`).

use super::*;
use ignite_core::protocol::hub::RunStage;

fn tree() -> TreeId {
    TreeId::new("tree-01").unwrap()
}

const MANIFEST: &str = "[family.counts]\nkind = \"regression\"\nadapter = \"jsonl\"\n\
     machine_relative = true\nplatforms = [\"macos\"]\nlist = \"lister\"\n\
     run = \"runner {checks}\"\ninputs = [\"src\"]\n\
     dispatch_paths = [\"src/bench/**\"]\n\
     [family.unit]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = [\"macos\"]\n\
     list = \"lister\"\nrun = \"runner {checks}\"\ninputs = [\"src\"]\n";

fn landing() -> RunOptions {
    RunOptions {
        verb: "land".to_owned(),
        class: Class::Land,
        stage: RunStage::Gate,
        rerun: false,
        ticket: Some("tk.7".parse().unwrap()),
        session: None,
        reserve: None,
    }
}

/// The landing gate of a change to `changed` on a machine whose count listing prints `digest`.
fn gated(changed: &str, digest: Option<&str>) -> GateRun {
    let world = world(MANIFEST, &[changed], FakeHistory::default());
    let counts = match digest {
        Some(digest) => format!("{{\"check\": \"counts:a\", \"digest\": \"{digest}\"}}"),
        None => "{\"check\": \"counts:a\"}".to_owned(),
    };
    *world.launcher.listing.lock().unwrap() = format!("{counts}\n{{\"check\": \"unit:b\"}}\n");
    world.checks.gate(&world.ctx, &tree(), &landing())
}

/// On a machine with no count setup, a change to the source that edits no benchmark file lands:
/// the count family is named as unmeasured and left to tip verification, and the unit family
/// still runs. On a machine with a setup, the same change runs the count check as before.
#[test]
fn a_family_this_machine_cannot_measure_is_left_to_tip_verification() {
    let here = gated("src/rules.rs", None);
    assert!(here.run.passed(), "{:?}", here.run);
    assert_eq!(here.run.unmeasured, ["counts"]);
    let ran: Vec<&str> = here.run.outcomes.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(ran, ["unit:b"]);
    let text = verbs::render(&verbs::gate_lines(&here));
    assert!(
        text.contains("1 family this machine cannot measure, left to tip verification: counts"),
        "{text}"
    );

    let elsewhere = gated("src/rules.rs", Some("bar-1"));
    assert!(elsewhere.run.passed(), "{:?}", elsewhere.run);
    assert!(elsewhere.run.unmeasured.is_empty());
    assert!(
        elsewhere
            .run
            .outcomes
            .iter()
            .any(|(check, outcome)| check.as_str() == "counts:a" && *outcome == Outcome::Pass),
        "{:?}",
        elsewhere.run.outcomes
    );
}

/// A change to one of the family's own files may be what broke the machine's setup, so a
/// listing without a digest still refuses that landing.
#[test]
fn a_change_to_the_family_s_own_files_still_needs_a_measurement() {
    let gated = gated("src/bench/limits.toml", None);
    assert!(!gated.run.passed());
    assert!(gated.run.unmeasured.is_empty());
    assert!(gated.has_incomplete(), "{:?}", gated.run);
}
