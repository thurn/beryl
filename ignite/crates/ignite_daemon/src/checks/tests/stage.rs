//! Each result the daemon stores says where its check ran, so the hub can tell checks that
//! guard the landing gate from checks that only run when an agent asks for them.

use ignite_core::protocol::hub::RunStage;

use super::*;

/// A jsonl family in the always set, so the gate runs every check it lists.
const ALWAYS: &str = "[family.zlint]\nkind = \"regression\"\nadapter = \"jsonl\"\n\
    platforms = \"any\"\nalways = true\nlist = \"lister\"\nrun = \"runner {checks}\"\n\
    inputs = [\"src\"]\n";

#[test]
fn a_gate_stores_its_results_as_gate_runs_and_an_agents_test_as_agent_runs() {
    let world = world(ALWAYS, &["src/a.py"], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"zlint:ok\"}\n{\"check\": \"zlint:cap\"}\n".to_owned();
    world
        .launcher
        .script("zlint:cap", &[Some("fail"), Some("fail")]);
    let tree = TreeId::new("tree-01").unwrap();
    let landing = RunOptions {
        verb: "land".to_owned(),
        class: Class::Land,
        stage: RunStage::Gate,
        rerun: false,
        ticket: Some("tk.7".parse().unwrap()),
        session: None,
        reserve: None,
    };

    world.checks.gate(&world.ctx, &tree, &landing);
    let mut stored: Vec<_> = world
        .hub
        .stored_results()
        .into_iter()
        .map(|r| (r.key.check.to_string(), r.outcome, r.stage))
        .collect();
    stored.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        stored,
        [
            ("zlint:cap".to_owned(), Outcome::Fail, Some(RunStage::Gate)),
            ("zlint:ok".to_owned(), Outcome::Pass, Some(RunStage::Gate)),
        ]
    );

    // Run again, since the gate's failure is cached.
    world
        .checks
        .run(&world.ctx, &tree, &[name("zlint:cap")], &options(true));
    let last = world.hub.stored_results().pop().unwrap();
    assert_eq!(last.key.check.as_str(), "zlint:cap");
    assert_eq!(last.stage, Some(RunStage::Agent));
}
