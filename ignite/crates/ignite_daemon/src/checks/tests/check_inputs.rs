//! `check_inputs`: a `jsonl` family that declares every input its checks may print is judged
//! by those and its declared inputs when the tree has no kept listing, rather than listed to
//! find out, and a check that prints any other input is refused.

use ignite_core::protocol::hub::RunStage;

use super::*;

/// A family whose checks play what a build makes, and print one data file of their own.
const REPOSITORY: &str = r#"
[product.player]
build = "make player"
inputs = ["engine/**"]
outputs = ["engine/target"]

[family.plays]
kind = "regression"
adapter = "jsonl"
platforms = "any"
needs = ["player"]
list = "lister plays"
run = "runner {checks}"
inputs = ["tools/plays.py"]
check_inputs = ["data/fixtures.json"]
"#;

const TRACKED: &[&str] = &[
    "data/fixtures.json",
    "docs/notes.md",
    "engine/src/lib.rs",
    "tools/plays.py",
];

fn repository() -> World {
    let world = world(REPOSITORY, &[], FakeHistory::default());
    for path in ["data", "data/fixtures.json", "docs", "docs/notes.md", "engine"] {
        world.git.set_object(path, Oid::new("a".repeat(40)).unwrap());
    }
    world
        .git
        .set_object("tools/plays.py", Oid::new("a".repeat(40)).unwrap());
    *world.launcher.listing.lock().unwrap() = "{\"check\": \"plays:one\"}\n\
         {\"check\": \"plays:fixture\", \"inputs\": [\"data/fixtures.json\"]}\n"
        .to_owned();
    world
}

fn tree_with(world: &World, changed: &[&str]) -> FakeTrees {
    let mut trees = FakeTrees::new(&world.dir, changed);
    trees.tracked = TRACKED.iter().map(|s| (*s).to_owned()).collect();
    trees
}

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

fn memory() -> rusqlite::Connection {
    ignite_store::local::open_in_memory().unwrap()
}

/// A landing that touched none of a family's inputs listed it anyway whenever no machine had
/// kept a listing of its tip, and listing such a family plays every check's subject. With
/// `check_inputs`, the gate judges it without a listing and leaves it out.
#[test]
fn a_change_to_nothing_it_reads_leaves_an_unlisted_family_out() {
    let world = repository();
    let checks = daemon(&world, memory(), tree_with(&world, &["docs/notes.md"]));

    let gated = checks.gate(&world.ctx, &TreeId::new("tree-01").unwrap(), &landing());

    assert_eq!(gated.run.out_of_scope, ["plays"]);
    assert!(world.launcher.commands("lister").is_empty(), "nothing listed");
    assert!(world.builds.requests().is_empty(), "nothing built");
}

#[test]
fn a_change_to_a_declared_check_input_lists_the_family() {
    let world = repository();
    let checks = daemon(&world, memory(), tree_with(&world, &["data/fixtures.json"]));

    let gated = checks.gate(&world.ctx, &TreeId::new("tree-01").unwrap(), &landing());

    assert!(gated.run.out_of_scope.is_empty(), "{:?}", gated.run.out_of_scope);
    assert_eq!(world.launcher.commands("lister").len(), 1);
    assert_eq!(outcome(&gated.run, "plays:fixture"), Outcome::Pass);
}

/// A check printing an input the declaration does not name could be left out of a change to
/// it, so the listing refuses it and the declaration has to grow first.
#[test]
fn a_check_printing_an_undeclared_input_is_refused() {
    let world = repository();
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"plays:fixture\", \"inputs\": [\"docs/notes.md\"]}\n".to_owned();
    let checks = daemon(&world, memory(), tree_with(&world, &["engine/src/lib.rs"]));

    let gated = checks.gate(&world.ctx, &TreeId::new("tree-01").unwrap(), &landing());

    assert!(!gated.run.passed(), "{gated:?}");
    assert_ne!(outcome(&gated.run, "plays:fixture"), Outcome::Pass);
}
