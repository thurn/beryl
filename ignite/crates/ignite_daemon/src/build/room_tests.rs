//! A build waits while the disk has less than [`START_BYTES`] free and another build is running,
//! instead of starting and failing with `ENOSPC` partway through. With no build running, nothing
//! will free space, so it builds at once.

use std::collections::VecDeque;

use super::*;
use crate::build::DiskRoom;
use crate::build::room::RECHECK;

const START_BYTES: u64 = 30 * ignite_core::capacity::BYTES_PER_GB;

/// A disk whose free space reads from a script, the last reading repeating once it runs out,
/// and whose pauses return at once.
#[derive(Default)]
struct FakeRoom {
    readings: Mutex<VecDeque<Option<u64>>>,
    reads: Mutex<usize>,
    pauses: Mutex<usize>,
}

impl FakeRoom {
    fn new(readings: &[Option<u64>]) -> Arc<Self> {
        Arc::new(Self {
            readings: Mutex::new(readings.iter().copied().collect()),
            ..Self::default()
        })
    }

    fn set(&self, readings: &[Option<u64>]) {
        *lock(&self.readings) = readings.iter().copied().collect();
    }

    fn reads(&self) -> usize {
        *lock(&self.reads)
    }

    fn pauses(&self) -> usize {
        *lock(&self.pauses)
    }
}

impl DiskRoom for FakeRoom {
    fn available(&self, _: &Path) -> Option<u64> {
        *lock(&self.reads) += 1;
        let mut readings = lock(&self.readings);
        if readings.len() > 1 {
            readings.pop_front().flatten()
        } else {
            readings.front().copied().flatten()
        }
    }

    fn pause(&self, _: std::time::Duration) {
        *lock(&self.pauses) += 1;
        thread::yield_now();
    }
}

/// The fixture's manager, made to wait for disk space on `room`.
fn with_room(name: &str, gated: bool, room: &Arc<FakeRoom>) -> Fixture {
    let mut f = fixture(name, gated);
    let manager = Arc::try_unwrap(f.manager).ok().unwrap();
    f.manager = Arc::new(manager.with_room(Arc::clone(room) as Arc<dyn DiskRoom>));
    f
}

/// Starts another build on a gated fixture, reading the disk once with room to spare, and
/// returns once its command is running.
fn run_another_build(f: &Fixture, room: &Arc<FakeRoom>) -> thread::JoinHandle<BuildResult> {
    room.set(&[Some(START_BYTES)]);
    f.run_a_build_elsewhere()
}

/// How many pauses one wait between two readings of the free space takes.
fn pauses_per_reading() -> usize {
    usize::try_from(RECHECK.as_millis() / super::flight::STOP_RECHECK.as_millis()).unwrap()
}

#[test]
fn a_build_waits_while_the_disk_is_short_and_starts_once_it_has_room() {
    let room = FakeRoom::new(&[]);
    let f = with_room("room-waits", true, &room);
    let other = run_another_build(&f, &room);
    room.set(&[Some(2), Some(START_BYTES - 1), Some(START_BYTES)]);
    let reads = room.reads();
    let waiter = {
        let manager = Arc::clone(&f.manager);
        thread::spawn(move || manager.ensure(&tree(), "tests", &[]))
    };
    f.launcher.wait_for(|state| state.active == 2);
    f.launcher.release_one();
    f.launcher.release_one();
    let result = waiter.join().unwrap();
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert!(matches!(other.join().unwrap(), BuildResult::Built { .. }));
    // Two readings were short, each followed by a wait, and the third had room.
    assert_eq!(room.reads() - reads, 3);
    assert_eq!(room.pauses(), 2 * pauses_per_reading());
    assert_eq!(f.launcher.builds().len(), 2);
}

/// A cloud container has one tree, whose outputs are under the ceiling and so are never cleaned.
/// Its disk can stay under half the ceiling for good, and a build that waited for room there
/// waited until the shell gave up on it.
#[test]
fn a_build_with_no_other_build_running_starts_on_a_short_disk() {
    let room = FakeRoom::new(&[Some(START_BYTES - 1)]);
    let f = with_room("room-alone", false, &room);
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(room.pauses(), 0);
}

/// Two builds short of disk space wait for a running build, and once it ends neither counts the
/// other, still preparing, as a build that could free space.
#[test]
fn builds_waiting_for_room_start_once_the_running_build_ends() {
    let room = FakeRoom::new(&[]);
    let f = with_room("room-two-waiting", true, &room);
    let mut manifest = (*f.manager.settings.manifest.get()).clone();
    manifest
        .products
        .get_mut("scripted-compile")
        .unwrap()
        .outputs = names(&["script-target"]);
    f.manager.settings.manifest.set(manifest);
    let other = run_another_build(&f, &room);
    room.set(&[Some(1)]);
    let spawn = |product: &'static str| {
        let manager = Arc::clone(&f.manager);
        thread::spawn(move || manager.ensure(&tree(), product, &[]))
    };
    let (first, second) = (spawn("tests"), spawn("scripted-compile"));
    while lock(&f.manager.state).preparing < 2 || room.pauses() == 0 {
        thread::yield_now();
    }
    // Releasing all three lets the running build end and both waiters build once they start.
    for _ in 0..3 {
        f.launcher.release_one();
    }
    assert!(matches!(other.join().unwrap(), BuildResult::Built { .. }));
    assert!(matches!(first.join().unwrap(), BuildResult::Built { .. }));
    assert!(matches!(second.join().unwrap(), BuildResult::Built { .. }));
    assert_eq!(f.launcher.builds().len(), 3);
}

#[test]
fn a_tree_that_holds_the_product_answers_without_reading_the_disk() {
    let room = FakeRoom::new(&[Some(START_BYTES * 2)]);
    let f = with_room("room-current", false, &room);
    assert!(matches!(
        f.manager.ensure(&tree(), "tests", &[]),
        BuildResult::Built { .. }
    ));
    room.set(&[Some(1)]);
    let reads = room.reads();
    assert_eq!(
        f.manager.ensure(&tree(), "tests", &[]),
        BuildResult::Current
    );
    assert_eq!(room.reads(), reads);
    assert_eq!(room.pauses(), 0);
}

#[test]
fn a_disk_whose_free_space_cannot_be_read_never_holds_a_build() {
    let room = FakeRoom::new(&[None]);
    let f = with_room("room-unreadable", false, &room);
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(room.pauses(), 0);
}

#[test]
fn a_stopped_request_stops_waiting_for_disk_space_and_builds_nothing() {
    let room = FakeRoom::new(&[]);
    let f = with_room("room-stopped", true, &room);
    let other = run_another_build(&f, &room);
    room.set(&[Some(1)]);
    let steps = crate::steps::Steps::new(Arc::new(ignite_core::time::SystemClock));
    let check = steps.begin(
        crate::steps::Kind::Verb("check".to_owned()),
        crate::steps::Work::default(),
    );
    let waiter = {
        let (manager, check) = (Arc::clone(&f.manager), Arc::clone(&check));
        thread::spawn(move || {
            let _entered = check.enter();
            manager.ensure(&tree(), "tests", &[])
        })
    };
    while room.pauses() == 0 {
        thread::yield_now();
    }
    check.request_stop().unwrap();
    let result = waiter.join().unwrap();
    let BuildResult::Failed { output, .. } = result else {
        panic!("{result:?}");
    };
    let text = fs::read_to_string(output).unwrap();
    assert!(text.contains("stopped waiting for disk space"), "{text}");
    assert_eq!(f.launcher.builds().len(), 1, "only the other build ran");
    f.launcher.release_one();
    assert!(matches!(other.join().unwrap(), BuildResult::Built { .. }));
    // Nothing was remembered as failing, so the next request with room builds.
    room.set(&[Some(START_BYTES)]);
    f.launcher.release_one();
    let next = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(next, BuildResult::Built { .. }), "{next:?}");
}

/// Independent compiled products can use the same tree at once. Neither gives a tree-wide
/// cleanup the command lock until both builds have published their results.
#[test]
fn independent_compiled_builds_run_together_and_hold_off_cleanup() {
    let trees = crate::trees::tests::Fixture::new(1, 1);
    let lease = trees.lease("T.1", false);
    let clock = Arc::new(ignite_core::time::SystemClock);
    let steps = crate::steps::Steps::new(clock);
    let git = fixture("parallel-compiled-inputs", false).git;
    let mut f = manager_in(lease.path.clone(), git, true);
    let manager = Arc::try_unwrap(f.manager).ok().unwrap();
    f.manager = Arc::new(manager.with_room(FakeRoom::new(&[Some(u64::MAX)])));
    f.manager.attach_trees(&trees.trees);
    let mut manifest = (*f.manager.settings.manifest.get()).clone();
    manifest
        .products
        .get_mut("scripted-compile")
        .unwrap()
        .outputs = names(&["other-target"]);
    f.manager.settings.manifest.set(manifest);

    let spawn = |product: &'static str| {
        let work = steps.begin(
            crate::steps::Kind::Verb("check".to_owned()),
            crate::steps::Work::default(),
        );
        let manager = f.manager.clone();
        let task = {
            let work = work.clone();
            thread::spawn(move || {
                let _entered = work.enter();
                manager.ensure(&tree(), product, &[])
            })
        };
        (work, task)
    };
    let (_, first) = spawn("tests");
    f.launcher.wait_for(|state| state.active == 1);
    let (second_work, second) = spawn("scripted-compile");
    let together = loop {
        if !second_work.waits().is_empty() || second.is_finished() {
            break false;
        }
        if f.launcher.with(|state| state.active == 2) {
            break true;
        }
        thread::yield_now();
    };

    let cleanup = crate::trees::command_lock(&lease.path).unwrap();
    let locked_during_both = matches!(cleanup.try_lock(), Err(fs::TryLockError::WouldBlock));
    if !locked_during_both {
        let _ = cleanup.unlock();
    }
    f.launcher.release_one();
    let built_first = first.join().unwrap();
    let locked_during_second = matches!(cleanup.try_lock(), Err(fs::TryLockError::WouldBlock));
    if !locked_during_second {
        let _ = cleanup.unlock();
    }
    f.launcher.release_one();
    let built_second = second.join().unwrap();

    assert!(together, "independent targets waited on one another");
    assert!(locked_during_both && locked_during_second);
    assert!(cleanup.try_lock().is_ok());
    assert!(matches!(built_first, BuildResult::Built { .. }));
    assert!(matches!(built_second, BuildResult::Built { .. }));
}
