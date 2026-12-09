//! Whether a landing gates in its ticket tree or in a landing tree.

use super::*;

/// tree-01 holds a build at the tip, the change's rebased commit; landing-1, the only landing
/// tree, holds one a commit behind. Every commit edits `a.txt`, which lies beside `out`.
fn ticket_built_at_the_tip() -> Fixture {
    let f = Fixture::new(1, 3);
    write(&f.repo.join(".worktrees/tree-01"), "out/built", "x");
    write(&f.repo.join(".worktrees/landing-1"), "out/built", "x");
    f.trees
        .record_build(&id("landing-1"), &f.commits[1])
        .unwrap();
    f
}

#[test]
fn the_ticket_tree_builds_less_when_its_build_is_nearer_the_change() {
    let f = ticket_built_at_the_tip();
    let change = ["a.txt".to_owned()];
    assert!(
        f.trees
            .ticket_builds_less(&id("tree-01"), &f.tip(), &f.tip(), &change)
            .unwrap()
    );
    // At the same distance the landing tree is kept, so that it moves nearer the tip.
    assert!(
        !f.trees
            .ticket_builds_less(&id("tree-01"), &f.commits[1], &f.tip(), &change)
            .unwrap()
    );
}

#[test]
fn a_ticket_tree_without_the_build_directory_the_change_wants_builds_more() {
    let f = ticket_built_at_the_tip();
    fs::remove_dir_all(f.repo.join(".worktrees/tree-01/out")).unwrap();
    let change = ["a.txt".to_owned()];
    assert!(
        !f.trees
            .ticket_builds_less(&id("tree-01"), &f.tip(), &f.tip(), &change)
            .unwrap()
    );
}

#[test]
fn with_no_free_landing_tree_the_ticket_tree_is_not_preferred() {
    let f = ticket_built_at_the_tip();
    let _held = f
        .trees
        .lease_landing("tip verification", &f.tip())
        .unwrap()
        .unwrap();
    let change = ["a.txt".to_owned()];
    assert!(
        !f.trees
            .ticket_builds_less(&id("tree-01"), &f.tip(), &f.tip(), &change)
            .unwrap()
    );
}

fn hold_build(f: &Fixture, product: &str, updated_at: &str, at: &Commit) {
    ignite_store::local::builds::set(
        &f.trees.lock().db,
        &ignite_store::local::rows::Build {
            tree: "tree-01".to_owned(),
            product: product.to_owned(),
            packages: "[]".to_owned(),
            hash: "h1".to_owned(),
            outcome: ignite_store::local::builds::HELD.to_owned(),
            output: None,
            updated_at: updated_at.to_owned(),
            built_commit: Some(at.to_string()),
        },
    )
    .unwrap();
}

/// A ticket tree's row records the commit its lease prebuilt; the checks the ticket runs there
/// record each build's commit only with the build, and the newest of those is what it built.
#[test]
fn a_ticket_tree_has_built_the_commit_of_its_newest_held_build() {
    let f = Fixture::new(1, 3);
    f.trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    assert_eq!(
        f.trees.ticket_built(&id("tree-01")).unwrap(),
        Some(f.commits[0].clone())
    );

    hold_build(&f, "client", "2026-12-09T10:00:00.000Z", &f.tip());
    hold_build(&f, "engine", "2026-12-09T09:00:00.000Z", &f.commits[1]);

    assert_eq!(f.trees.ticket_built(&id("tree-01")).unwrap(), Some(f.tip()));
}
