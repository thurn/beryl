//! A family with `stage = "after-master"` that a machine's `families` list leaves out: dispatch
//! may give that machine a ticket naming the family's files, so its landing gate must leave the
//! family to tip verification rather than fail.

use super::*;
use ignite_core::protocol::hub::RunStage;

fn tree() -> TreeId {
    TreeId::new("tree-01").unwrap()
}

const MANIFEST: &str = "[family.counts]\nkind = \"regression\"\nstage = \"after-master\"\n\
     adapter = \"jsonl\"\nplatforms = [\"macos\", \"windows\", \"linux\"]\n\
     defer_platforms = [\"windows\", \"linux\"]\nlist = \"lister\"\nrun = \"runner {checks}\"\n\
     inputs = [\"engine\"]\ndispatch_paths = [\"engine/families/**\"]\n\
     [family.unit]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = [\"macos\"]\n\
     list = \"lister\"\nrun = \"runner {checks}\"\ninputs = [\"engine\"]\n";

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

/// A Mac without a count guest lands a keystone family file: the count family is named as
/// deferred to tip verification, not as incomplete, and the landing's own family still runs. A
/// Mac that runs the count family scopes it as before.
#[test]
fn a_machine_without_an_after_master_family_defers_it_to_tip_verification() {
    let gated = |families: Option<&[&str]>| {
        let mut world = world(
            MANIFEST,
            &["engine/families/ward.toml"],
            FakeHistory::default(),
        );
        *world.launcher.listing.lock().unwrap() =
            "{\"check\": \"counts:a\"}\n{\"check\": \"unit:b\"}\n".to_owned();
        Arc::get_mut(&mut world.checks).unwrap().settings.families =
            families.map(|list| list.iter().map(|name| (*name).to_owned()).collect());
        world.checks.gate(&world.ctx, &tree(), &landing())
    };

    let without = gated(Some(&["unit"]));
    assert_eq!(without.deferred, ["counts"]);
    assert_eq!(without.scoped, ["unit"]);
    assert!(
        without.run.incomplete_families.is_empty(),
        "{:?}",
        without.run.incomplete_families
    );
    let text = verbs::render(&verbs::gate_lines(&without));
    assert!(
        text.contains("this machine does not run, left to tip verification: counts"),
        "{text}"
    );

    let with = gated(Some(&["unit", "counts"]));
    assert!(with.deferred.is_empty(), "{:?}", with.deferred);
    assert_eq!(with.scoped, ["counts", "unit"]);
}
