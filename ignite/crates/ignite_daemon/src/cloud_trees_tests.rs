//! A cloud landing borrows the checkout as its landing tree and gives it back on its branch.

use std::fs;

use ignite_git::refs;

use super::*;
use crate::trees::tests::Fixture;

/// A machine with one ticket tree leased on its branch at the tip, and no landing tree, as a
/// cloud container's checkout is.
fn container() -> (Fixture, crate::trees::TreeLease, CloudLandTrees) {
    let f = Fixture::with_landing(1, 0, 3);
    let lease = f.lease("T.1", false);
    let land = CloudLandTrees::new(MachineTrees {
        trees: f.trees.clone(),
    });
    (f, lease, land)
}

#[test]
fn a_clean_checkout_is_lent_at_the_commit_and_given_back_on_its_branch() {
    let (f, lease, land) = container();
    let older = refs::first_parents(&lease.path, &f.tip(), 2).unwrap()[1].clone();

    let lent = land.lease_landing("L:replay", &older).unwrap().unwrap();
    assert_eq!(lent.tree, lease.tree);
    assert_eq!(refs::head(&lease.path).unwrap(), older);
    assert_eq!(refs::branch(&lease.path).unwrap(), None);
    // Asked again while lent, the same checkout moves to the new commit.
    let again = land.lease_landing("L:base", &f.tip()).unwrap().unwrap();
    assert_eq!(again.tree, lease.tree);
    assert_eq!(refs::head(&lease.path).unwrap(), f.tip());

    land.release_landing(&lent.tree, Some(&f.tip())).unwrap();
    assert_eq!(
        refs::branch(&lease.path).unwrap().as_deref(),
        Some(lease.branch.as_str())
    );
    assert_eq!(refs::head(&lease.path).unwrap(), lease.at);
    assert!(land.lent().is_none());
}

#[test]
fn a_checkout_with_edits_is_not_lent() {
    let (f, lease, land) = container();
    fs::write(lease.path.join("a.txt"), "an edit\n").unwrap();
    assert!(land.lease_landing("L:replay", &f.tip()).unwrap().is_none());
    assert_eq!(
        refs::branch(&lease.path).unwrap().as_deref(),
        Some(lease.branch.as_str())
    );
    assert_eq!(
        fs::read_to_string(lease.path.join("a.txt")).unwrap(),
        "an edit\n"
    );
}

#[test]
fn the_gate_asking_for_the_commit_the_checkout_holds_gates_in_the_ticket_tree() {
    let (f, lease, land) = container();
    assert!(land.lease_landing("L", &f.tip()).unwrap().is_none());
    assert_eq!(
        refs::branch(&lease.path).unwrap().as_deref(),
        Some(lease.branch.as_str())
    );
    assert!(land.lent().is_none());
}

#[test]
fn an_interrupted_verb_can_only_restore_its_own_borrowed_checkout() {
    use crate::host::LandingTrees;

    let (f, lease, land) = container();
    let older = refs::first_parents(&lease.path, &f.tip(), 2).unwrap()[1].clone();
    let owner = Handle::new("L-33").unwrap();
    let other = Handle::new("L-34").unwrap();

    assert!(land.lease("L:base", &owner, &older, 0).unwrap().is_some());
    assert!(land.lease("L:base", &other, &older, 0).unwrap().is_none());
    land.abandon(&other).unwrap();
    assert_eq!(refs::branch(&lease.path).unwrap(), None);

    land.abandon(&owner).unwrap();
    assert_eq!(refs::branch(&lease.path).unwrap(), Some(lease.branch));
    assert_eq!(refs::head(&lease.path).unwrap(), lease.at);
}
