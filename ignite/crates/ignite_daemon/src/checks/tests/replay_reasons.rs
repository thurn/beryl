//! What the landing's replay recheck (`LandGate::run_checks`) reports for a check that could
//! not run. A landing refused with "the replay check did not complete" and no output once left
//! its worker nothing to fix, so the reason must reach the refusal.

use super::*;
use crate::land::env::{ChecksGate, GateTree, LandGate};

fn recheck(world: &World, check: &str) -> Vec<crate::land::env::CheckVerdict> {
    let gate = ChecksGate {
        checks: world.checks.clone(),
    };
    let tree = GateTree {
        tree: TreeId::new("tree-01").unwrap(),
        path: world.dir.clone(),
    };
    gate.run_checks(&world.ctx, &tree, &[name(check)], &options(false))
}

#[test]
fn a_tree_that_cannot_be_read_gives_each_check_the_reason() {
    let world = jsonl_world();
    fs::create_dir_all(world.dir.join("checks")).unwrap();
    fs::write(world.dir.join("checks/broken.toml"), "[family.unit\n").unwrap();
    let verdicts = recheck(&world, "unit:a");
    assert_eq!(verdicts.len(), 1, "{verdicts:?}");
    assert_eq!(verdicts[0].outcome, Outcome::Incomplete);
    assert!(
        verdicts[0].output.contains("could not be read"),
        "{}",
        verdicts[0].output
    );
}

#[test]
fn a_family_whose_listing_fails_gives_its_checks_the_reason() {
    let world = jsonl_world();
    *world.launcher.list_exit.lock().unwrap() = 1;
    let verdicts = recheck(&world, "unit:a");
    assert_eq!(verdicts.len(), 1, "{verdicts:?}");
    assert_eq!(verdicts[0].outcome, Outcome::Incomplete);
    assert!(
        verdicts[0]
            .output
            .contains("listing the unit checks failed"),
        "{}",
        verdicts[0].output
    );
}
