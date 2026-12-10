//! Seeding a compiling ticket's tree from a landing tree that a landing or tip verification
//! holds. Tip verification builds every product in a landing tree, so such a tree is often the
//! one whose build is nearest the tip, and it used to be passed over as a donor while in use.

use std::fs::File;
use std::time::{Duration, SystemTime};

use super::seed::{Held, copies_are_clones_here, fake_target, modified, set_time, trees_with};
use super::*;

/// tree-01 last built one commit past the first and holds no build; tree-02 is free and holds a
/// build three commits behind the tip; landing-1 is held by tip verification with a build at
/// the tip. Every donor holds `bin`, which tree-01 lacks. Returns the fixture and landing-1's
/// lease.
fn busy_landing_tree_at_the_tip() -> (Fixture, TreeLease) {
    let f = Fixture::new(2, 4);
    f.trees.record_build(&id("tree-01"), &f.commits[1]).unwrap();
    f.trees.record_build(&id("tree-02"), &f.commits[0]).unwrap();
    let free = f.repo.join(".worktrees/tree-02");
    fake_target(&free);
    write(&free, "out/debug/deps/marker", "tree-02");
    f.builds.hold(&id("tree-02"), "bin");
    f.trees.record_build(&id("landing-1"), &f.tip()).unwrap();
    let landing = f
        .trees
        .lease_landing("tip verification", &f.tip())
        .unwrap()
        .unwrap();
    fake_target(&landing.path);
    write(&landing.path, "out/debug/deps/marker", "landing-1");
    f.builds.hold(&landing.tree, "bin");
    (f, landing)
}

#[test]
fn a_busy_landing_tree_at_the_tip_beats_a_free_tree_three_commits_behind() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, landing) = busy_landing_tree_at_the_tip();

    let lease = f.lease("T.1", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "landing-1"
    );
    assert_eq!(f.state(landing.tree.as_str()), "landing");
}

/// A landing's build holds Cargo's lock in the landing tree, and a copy taken then could mix
/// files from before and after the build, so the seed copies the next donor.
#[test]
fn a_busy_landing_tree_whose_cargo_lock_is_held_is_passed_over() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, landing) = busy_landing_tree_at_the_tip();
    let lock = File::open(landing.path.join("out/debug/.cargo-lock")).unwrap();
    lock.try_lock().unwrap();

    let lease = f.lease("T.1", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "tree-02"
    );
}

/// A landing that ends during the copy frees its tree, and the next lease of that tree resets
/// its checkout. The copy holds the tree's command lock shared, which the reset needs
/// exclusively, so no lease takes the tree until the copy ends. The copied tree's files take
/// the landing tree's modification times only where their content matches.
#[test]
fn a_landing_tree_is_not_reset_while_a_seed_copies_it() {
    if !copies_are_clones_here() {
        return;
    }
    let f = Fixture::new(1, 2);
    let builds = Arc::new(Held::default());
    let trees = trees_with(&f, builds.clone());
    trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    trees.record_build(&id("landing-1"), &f.tip()).unwrap();
    let landing = trees.lease_landing("gate", &f.tip()).unwrap().unwrap();
    fake_target(&landing.path);
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    // `.gitignore` is the same in both trees; `a.txt` is edited in the landing tree.
    set_time(&landing.path.join(".gitignore"), old);
    write(&landing.path, "a.txt", "edited\n");
    set_time(&landing.path.join("a.txt"), old);
    builds.set_held(true);

    let lease = match trees.lease(f.request("T.1", true)).unwrap() {
        Lease::Ready(lease) => lease,
        Lease::Waiting(waiter) => panic!("{}", waiter.reason()),
    };
    // The seed is held partway through the copy.
    assert_eq!(lease.tree.as_str(), "tree-01");
    builds.until_called("forget tree-01");
    assert!(
        super::super::slots::try_exclusive(&landing.path)
            .unwrap()
            .is_none(),
        "the copy holds the landing tree's command lock"
    );
    trees
        .release_landing(&landing.tree, Some(&f.tip()))
        .unwrap();
    assert!(
        trees.lease_landing("next", &f.tip()).unwrap().is_none(),
        "a lease that would reset the landing tree is refused during the copy"
    );

    builds.set_held(false);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert!(lease.path.join("out/debug/deps/libfoo-1.rlib").exists());
    assert_eq!(modified(&lease.path.join(".gitignore")), old);
    assert!(
        modified(&lease.path.join("a.txt")) > old,
        "a file that differs is touched"
    );
    assert!(trees.lease_landing("next", &f.tip()).unwrap().is_some());
}

/// With every build slot held, a gate's seed used to copy nothing, and the tree's first build
/// then cleared an idle tree and compiled from nothing. The seed now clears the slot itself,
/// sparing its donor even when the donor is the idle tree used longest ago, and records the
/// clear as a `clean` tree event.
#[test]
fn a_seed_with_every_slot_held_clears_another_idle_tree_and_copies_its_donor() {
    if !copies_are_clones_here() {
        return;
    }
    let mut f = Fixture::new(3, 2);
    f.trees = Trees::new(
        f.trees.config().clone(),
        open_in_memory().unwrap(),
        f.clock.clone(),
        f.builds.clone(),
    )
    .with_tree_records(
        ignite_core::ids::MachineId::new("test-host").unwrap(),
        "test-version".to_owned(),
        None,
    );
    crate::fleet_notice::write(
        &f.trees.lock().db,
        &ignite_core::fleet::FleetNotice {
            trees: ignite_core::fleet::TreeSettings {
                tree_ceiling_gb: 100,
                tree_space_gb: Some(ignite_core::fleet::TreeSpace::Gigabytes(300)),
                ..ignite_core::fleet::TreeSettings::default()
            },
            ..ignite_core::fleet::FleetNotice::default()
        },
    )
    .unwrap();
    // The donor holds a build at the tip and was freed first; the idle tree holds an older
    // build. The leased tree holds none.
    let release = |f: &Fixture, lease: &TreeLease, at: &Commit| {
        store::release(
            &f.trees.lock().db,
            lease.tree.as_str(),
            Some(at.as_str()),
            &f.trees.now(),
        )
        .unwrap();
    };
    let donor = f.lease("T.D", false);
    let idle = f.lease("T.I", false);
    let lease = f.lease("T.1", false);
    fake_target(&donor.path);
    fake_target(&idle.path);
    release(&f, &donor, &f.tip());
    f.clock.advance(10.0);
    release(&f, &idle, &f.commits[0]);
    assert!(
        f.trees
            .take_build_slot(&lease.tree, &[], false)
            .unwrap()
            .is_none(),
        "both ordinary slots are held"
    );

    let seeded = f
        .trees
        .seed_for_gate(&lease.tree, &f.commits[0], &f.tip())
        .expect("the seed clears a slot");

    assert_eq!(seeded.donor, donor.tree);
    assert!(lease.path.join("out/debug/deps/libfoo-1.rlib").is_file());
    assert!(donor.path.join("out/debug/deps/libfoo-1.rlib").is_file());
    assert!(!idle.path.join("out").exists());
    let hub = ignite_core::fakes::FakeHub::default();
    crate::outbox::flush(&f.trees.lock().db, &hub).unwrap();
    let cleans: Vec<_> = hub
        .stored_records()
        .into_iter()
        .filter(|record| record.verb == "clean")
        .map(|record| (record.tree, record.family))
        .collect();
    assert_eq!(
        cleans,
        [(
            Some(idle.tree.clone()),
            Some("build directories for a build slot".to_owned())
        )]
    );
}
