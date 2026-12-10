//! Cargo's package arguments and the feature comparison: a subset whose features differ builds
//! the whole workspace, and a product's `exclude` leaves packages out of it.

use super::*;

/// Every tip round's Rust batches failed with "enables different features than the whole
/// workspace", because a batch builds a few packages and the repository's workspace enables different
/// features for nearly every subset. Such a subset now builds the whole workspace instead.
#[test]
fn a_subset_that_changes_shared_features_builds_the_whole_workspace() {
    let f = fixture("features", false);
    f.launcher.with(|s| {
        s.subset_tree = "a v0.1.0 (/t/a)|\nserde v1.0.0|default,std (*)\nlibc v0.2.0|\n".into();
        s.whole_tree = "a v0.1.0 (/t/a)|\nserde v1.0.0|default,derive,std\nlibc v0.2.0|\n".into();
    });
    let result = f.manager.ensure(&tree(), "tests", &names(&["a"]));
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    let builds = f.launcher.builds();
    assert_eq!(builds.len(), 1);
    assert!(builds[0].contains(&"--workspace".to_owned()), "{builds:?}");
    assert!(!builds[0].contains(&"-p".to_owned()), "{builds:?}");
    // The comparison is remembered until a Cargo file changes, and the whole build is current.
    f.manager.ensure(&tree(), "tests", &names(&["a"]));
    assert_eq!(f.launcher.tree_runs(), 2);
    assert_eq!(f.launcher.builds().len(), 1);
    f.git.set_object("Cargo.lock", oid('2'));
    f.manager.ensure(&tree(), "tests", &names(&["a"]));
    assert_eq!(f.launcher.tree_runs(), 4);
}

/// The Rust families built the workspace without one package while the test binaries' build
/// took the whole workspace, so Cargo compiled every crate twice with different features. A
/// product's `exclude` now leaves the package out of its whole build and of the comparison.
#[test]
fn a_whole_build_and_its_feature_tree_leave_out_excluded_packages() {
    let f = fixture("exclude", false);
    f.launcher
        .with(|s| s.subset_tree = "serde v1.0.0|std\n".into());
    f.manager.ensure(&tree(), "tests-less-b", &names(&["a"]));
    let less_b = names(&["cargo", "test", "--no-run", "--workspace", "--exclude", "b"]);
    assert_eq!(f.launcher.builds(), std::slice::from_ref(&less_b));
    let whole_tree = f
        .launcher
        .with(|s| s.runs.iter().any(|r| r.args.ends_with(&less_b[3..])));
    assert!(whole_tree, "the whole feature tree did not leave out b");
}

/// A command without `{packages}` builds the same thing for any packages, so it compares no
/// feature trees and is one request whichever packages its callers name.
#[test]
fn a_command_without_packages_compares_no_features() {
    let f = fixture("fixed", false);
    f.manager.ensure(&tree(), "fixed", &names(&["a"]));
    let second = f.manager.ensure(&tree(), "fixed", &names(&["b"]));
    assert_eq!((second, f.launcher.tree_runs()), (BuildResult::Current, 0));
}

/// A cargo-nextest run selects the packages the build selected, so it compiles nothing more:
/// the packages named when their features match the whole workspace's, and none, the whole
/// workspace, when they differ.
#[test]
fn a_command_selects_the_packages_its_build_selects() {
    let f = fixture("selected", false);
    let a = names(&["a"]);
    assert_eq!(f.manager.selected(&tree(), "tests", &a), a);
    assert_eq!(f.manager.selected(&tree(), "fixed", &a), a);
    let f = fixture("selected-whole", false);
    f.launcher.with(|s| {
        s.subset_tree = "serde v1.0.0|std\n".into();
        s.whole_tree = "serde v1.0.0|derive,std\n".into();
    });
    assert!(f.manager.selected(&tree(), "tests", &a).is_empty());
}

#[test]
fn feature_differences_ignore_feature_nodes_and_repeats() {
    let whole = "x v1|a,b\nx feature \"a\"\nx v1|a,b (*)\ny v2|\n";
    assert!(feature_differences(whole, "x v1|a,b\ny v2|\n").is_empty());
    assert_eq!(feature_differences(whole, "x v1|a\n"), ["x"]);
}

/// Listing a family builds the whole workspace when it cannot reuse a listing, and running its
/// uncached checks then asks for only those checks' packages. When their features match the whole
/// workspace's, the binaries are already built and must not run or record a second build.
#[test]
fn a_subset_is_current_when_the_whole_workspace_is_already_current() {
    let f = fixture("whole-covers-subset", false);
    let whole = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(whole, BuildResult::Built { .. }), "{whole:?}");
    let subset = f.manager.ensure(&tree(), "tests", &names(&["a"]));
    assert_eq!(subset, BuildResult::Current);
    assert_eq!(f.launcher.builds().len(), 1);
}

/// The whole workspace's feature tree is shared by every tree at the same state of the Cargo
/// files, and Cargo names each local package with its directory, which differs between trees.
/// Every workspace package compared as different, so `ignite test` in any tree but the first
/// built the whole workspace's test binaries. A local package now compares without its
/// directory, and a git source still compares in full.
#[test]
fn a_feature_tree_from_another_tree_still_matches() {
    let whole = "a v0.1.0 (/trees/tree-01/a)|\nserde v1.0.0|std\n\
                 n v1.0.0 (https://github.com/o/n#c8d6e3ef)|\nw v0.1.0 (C:\\t1\\w)|x\n";
    let subset = "a v0.1.0 (/trees/tree-02/a)|\nserde v1.0.0|std\n\
                  n v1.0.0 (https://github.com/o/n#c8d6e3ef)|\nw v0.1.0 (C:\\t2\\w)|x\n";
    assert!(feature_differences(whole, subset).is_empty());
    let other_rev = "n v1.0.0 (https://github.com/o/n#0000)|\n";
    assert_eq!(feature_differences(whole, other_rev), ["n"]);
    let f = fixture("selected-other-tree", false);
    f.launcher.with(|s| {
        s.subset_tree = "a v0.1.0 (/trees/tree-02/a)|\nserde v1.0.0|std\n".into();
        s.whole_tree = "a v0.1.0 (/trees/tree-01/a)|\nserde v1.0.0|std\n".into();
    });
    let a = names(&["a"]);
    assert_eq!(f.manager.selected(&tree(), "tests", &a), a);
}
