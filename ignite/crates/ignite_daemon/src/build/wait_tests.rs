//! Build wait status and cancellation with builds held open by the test launcher.

use ignite_core::fakes::FakeClock;
use ignite_core::ids::Handle;
use ignite_core::time::Timestamp;

use super::*;
use crate::steps::{Kind, Steps, Work};

#[test]
fn a_queued_build_reports_the_holder_and_keeps_the_wait_age_when_it_changes() {
    let f = fixture("wait-holder", true);
    let mut manifest = (*f.manager.settings.manifest.get()).clone();
    manifest.products.get_mut("fixed").unwrap().outputs = names(&["other-target"]);
    // A nested output can be deleted by its parent build.
    manifest.products.get_mut("lint").unwrap().outputs = names(&["target", "other-target/lints"]);
    f.manager.settings.manifest.set(manifest);
    let clock = Arc::new(FakeClock::new(Timestamp::from_millis(0)));
    let steps = Steps::new(clock.clone());

    let first = {
        let work = steps.begin(Kind::Verb("check".to_owned()), Work::default());
        work.attach_handle(&Handle::new("C-1").unwrap());
        let manager = f.manager.clone();
        thread::spawn(move || {
            let _entered = work.enter();
            manager.ensure(&tree(), "fixed", &[])
        })
    };
    f.launcher.wait_for(|s| s.active == 1);
    let second = {
        let work = steps.begin(
            Kind::Loop("ignite-lease-prebuild".to_owned()),
            Work::default(),
        );
        let manager = f.manager.clone();
        thread::spawn(move || {
            let _entered = work.enter();
            manager.ensure(&tree(), "tests", &[])
        })
    };
    f.launcher.wait_for(|s| s.active == 2);

    let gate = steps.begin(Kind::Verb("check".to_owned()), Work::default());
    let progress = gate.subscribe();
    let queued = {
        let (manager, gate) = (f.manager.clone(), gate.clone());
        thread::spawn(move || {
            let _entered = gate.enter();
            manager.ensure(&tree(), "lint", &[])
        })
    };
    let next_wait = || loop {
        let line = progress.recv().unwrap();
        if line.starts_with("waiting for ") {
            break line;
        }
    };
    assert_eq!(
        next_wait(),
        "waiting for the build of fixed in tree-01 (ignite check C-1) to finish before building lint"
    );
    assert_eq!(gate.build_wait().unwrap().1, clock.now());
    clock.advance(180.0);
    f.launcher.release_one();
    assert!(matches!(first.join().unwrap(), BuildResult::Built { .. }));
    assert_eq!(
        next_wait(),
        "waiting for the build of tests in tree-01 (ignite-lease-prebuild) to finish before building lint"
    );
    let view = gate.view();
    assert_eq!(view.waiting_s, Some(180.0));
    assert_eq!(gate.build_wait().unwrap().1, clock.now());
    assert!(view.doing().contains("ignite-lease-prebuild"));
    assert_eq!(f.launcher.builds().len(), 2);

    clock.advance(12.0);
    f.launcher.release_one();
    assert!(matches!(second.join().unwrap(), BuildResult::Built { .. }));
    f.launcher.wait_for(|s| s.builds == 3);
    f.launcher.release_one();
    assert!(matches!(queued.join().unwrap(), BuildResult::Built { .. }));
    assert!(gate.view().waiting_for.is_none());
    assert!(gate.build_wait().is_none());
    assert_eq!(gate.waited_for("build-outputs"), Some(180.0));
    assert_eq!(gate.waited_for("lease-build"), Some(12.0));
}

#[test]
fn joined_and_queued_requests_follow_build_output_until_the_owner_disappears() {
    let f = fixture("wait-progress", true);
    let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
    let steps = Steps::new(clock.clone());
    let check = || steps.begin(Kind::Verb("check".to_owned()), Work::default());
    let owner = check();
    owner.attach_handle(&Handle::new("C-1").unwrap());
    let ensure = |work: &Arc<crate::steps::Activity>, product| {
        let (manager, work) = (f.manager.clone(), work.clone());
        thread::spawn(move || {
            let _entered = work.enter();
            manager.ensure(&tree(), product, &[])
        })
    };
    let building = ensure(&owner, "tests");
    f.launcher.wait_for(|s| s.active == 1);
    let wait = |work: &Arc<crate::steps::Activity>, product| {
        let progress = work.subscribe();
        let thread = ensure(work, product);
        while !progress.recv().unwrap().starts_with("waiting for ") {}
        thread
    };
    let joined = check();
    let joining = wait(&joined, "tests");
    let queued = check();
    let queuing = wait(&queued, "lint");
    let assert_progress_at = |at| {
        for waiter in [&joined, &queued] {
            let (what, when) = waiter.build_wait().unwrap();
            assert!(
                what.contains("the build of tests in tree-01 (ignite check C-1)"),
                "{what}"
            );
            assert_eq!(when, at);
        }
    };
    assert_progress_at(clock.now());

    clock.advance(1_000.0);
    let output = f.dir.join("live-output.log");
    fs::write(&output, "Compiling test helpers").unwrap();
    assert_progress_at(clock.now());

    clock.advance(1_000.0);
    let units = f.launcher.with(|s| {
        s.runs
            .last()
            .unwrap()
            .env
            .iter()
            .find(|(key, _)| key == UNITS_ENV)
            .unwrap()
            .1
            .clone()
    });
    fs::write(units, "a finished compiler unit").unwrap();
    let last = clock.now();
    assert_progress_at(last);

    // The verb process can end or keep mirroring its outer step while a daemon thread
    // still holds the output directories. Neither should refresh the build's stall age.
    owner.finish();
    clock.advance(1_000.0);
    queued.report(Some("new check step"), &[], None, None);
    fs::write(output, "Compiling test helpers after owner exit").unwrap();
    assert_progress_at(last);
    assert_eq!(queued.view().waiting_s, Some(3_000.0));

    queued.request_stop().unwrap();
    assert!(matches!(
        queuing.join().unwrap(),
        BuildResult::Failed { .. }
    ));
    f.launcher.release_one();
    assert!(matches!(
        building.join().unwrap(),
        BuildResult::Built { .. }
    ));
    assert_eq!(joining.join().unwrap(), BuildResult::Current);
    assert_eq!(f.launcher.builds().len(), 1);
    assert_eq!(joined.waited_for("shared-build"), Some(3_000.0));
    assert_eq!(joined.waited_for("build-outputs"), None);
    assert_eq!(queued.waited_for("build-outputs"), Some(3_000.0));
    assert_eq!(queued.waited_for("shared-build"), None);
}

/// A command stopped while its build waited, joined to another command's build of the same
/// state or for another build writing the same outputs, went on waiting until that build ended.
/// Both waits now give up once the work that asked is stopped, and the build they waited on runs
/// on.
#[test]
fn a_stopped_request_stops_waiting_for_another_build() {
    let f = fixture("stopped-wait", true);
    let first = {
        let manager = Arc::clone(&f.manager);
        thread::spawn(move || manager.ensure(&tree(), "tests", &[]))
    };
    f.launcher.wait_for(|s| s.active == 1);
    let steps = crate::steps::Steps::new(Arc::new(ignite_core::time::SystemClock));
    for (product, waiting) in [("tests", (1, 0)), ("lint", (0, 1))] {
        let check = steps.begin(
            crate::steps::Kind::Verb("check".to_owned()),
            crate::steps::Work::default(),
        );
        let waiter = {
            let (manager, check) = (Arc::clone(&f.manager), Arc::clone(&check));
            thread::spawn(move || {
                let _entered = check.enter();
                manager.ensure(&tree(), product, &[])
            })
        };
        until_waiting(&f.manager, waiting);
        check.request_stop().unwrap();
        let result = waiter.join().unwrap();
        let BuildResult::Failed { output, .. } = result else {
            panic!("{product}: {result:?}");
        };
        let text = fs::read_to_string(output).unwrap();
        assert!(text.contains("its work was asked to stop"), "{text}");
        assert_eq!(f.manager.waiting(), (0, 0));
    }
    // The build they waited on is still the only one, and finishes as before.
    assert_eq!(f.launcher.with(|s| s.active), 1);
    f.launcher.release_one();
    assert!(matches!(first.join().unwrap(), BuildResult::Built { .. }));
    assert_eq!(f.launcher.builds().len(), 1);
}

/// While the tree's lease copies another tree's build into it, a build waits for the copy and
/// says so, and starts once the copy is done: the copy deletes and replaces the target
/// directories the build would write.
#[test]
fn a_build_waits_while_its_tree_is_seeded_and_says_so() {
    let f = fixture("seeding", false);
    let seeding = crate::trees::Seeding::start(f.dir.clone(), tree());
    let steps = crate::steps::Steps::new(Arc::new(ignite_core::time::SystemClock));
    let work = steps.begin(
        crate::steps::Kind::Verb("test".to_owned()),
        crate::steps::Work::default(),
    );
    let waiter = {
        let (manager, work) = (Arc::clone(&f.manager), Arc::clone(&work));
        thread::spawn(move || {
            let _entered = work.enter();
            manager.ensure(&tree(), "tests", &[])
        })
    };
    while work.waits().is_empty() {
        assert!(!waiter.is_finished(), "{:?}", waiter.join());
        thread::yield_now();
    }
    assert_eq!(work.waits(), ["tree-01's build directories to be copied"]);
    assert!(f.launcher.builds().is_empty());

    drop(seeding);

    let result = waiter.join().unwrap();
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(f.launcher.builds().len(), 1);
}

/// A fresh lease builds every prebuild product in turn, and a command in the tree that needed
/// another product waited for each of them. The lease's build is a guess, so a command that
/// asks for a product now stops it, and builds once the build already running ends.
#[test]
fn a_lease_build_gives_way_to_a_command_that_asks_for_another_product() {
    let f = fixture("prebuild-yields", true);
    let steps = Steps::new(Arc::new(FakeClock::new(Timestamp::from_millis(0))));
    let lease = steps.begin(
        Kind::Loop("ignite-lease-prebuild".to_owned()),
        Work::default(),
    );
    let guessed = {
        let (manager, lease) = (f.manager.clone(), lease.clone());
        thread::spawn(move || {
            let _entered = lease.enter();
            manager.ensure(&tree(), "tests", &[])
        })
    };
    f.launcher.wait_for(|s| s.active == 1);
    assert!(!lease.stop_requested());

    let gate = steps.begin(Kind::Verb("land".to_owned()), Work::default());
    let progress = gate.subscribe();
    let asked = {
        let (manager, gate) = (f.manager.clone(), gate.clone());
        thread::spawn(move || {
            let _entered = gate.enter();
            manager.ensure(&tree(), "lint", &[])
        })
    };
    while !progress.recv().unwrap().starts_with("waiting for ") {}
    assert!(lease.stop_requested());

    f.launcher.release_one();
    let _ = guessed.join().unwrap();
    f.launcher.wait_for(|s| s.active == 1);
    f.launcher.release_one();
    assert!(matches!(asked.join().unwrap(), BuildResult::Built { .. }));
}

/// One lease build waiting on another does not stop it: neither knows what the holder needs.
#[test]
fn a_lease_build_does_not_stop_another_guess() {
    let f = fixture("prebuild-no-yield", true);
    let steps = Steps::new(Arc::new(FakeClock::new(Timestamp::from_millis(0))));
    let first = steps.begin(
        Kind::Loop("ignite-idle-prebuild".to_owned()),
        Work::default(),
    );
    let running = {
        let (manager, first) = (f.manager.clone(), first.clone());
        thread::spawn(move || {
            let _entered = first.enter();
            manager.ensure(&tree(), "tests", &[])
        })
    };
    f.launcher.wait_for(|s| s.active == 1);
    let second = steps.begin(
        Kind::Loop("ignite-lease-prebuild".to_owned()),
        Work::default(),
    );
    let progress = second.subscribe();
    let queued = {
        let (manager, second) = (f.manager.clone(), second.clone());
        thread::spawn(move || {
            let _entered = second.enter();
            manager.ensure(&tree(), "lint", &[])
        })
    };
    while !progress.recv().unwrap().starts_with("waiting for ") {}
    assert!(!first.stop_requested());
    f.launcher.release_one();
    assert!(matches!(running.join().unwrap(), BuildResult::Built { .. }));
    f.launcher.wait_for(|s| s.active == 1);
    f.launcher.release_one();
    assert!(matches!(queued.join().unwrap(), BuildResult::Built { .. }));
}
