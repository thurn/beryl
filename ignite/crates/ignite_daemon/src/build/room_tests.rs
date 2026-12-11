//! A build waits while the disk has less free space than its estimate (the fallback, half the
//! tree ceiling, below [`START_BYTES`], for a product with no measurements) and another build that
//! could free space is running, instead of starting and failing with `ENOSPC` partway through. A
//! build alone on its machine starts at once, because nothing would ever free space for it,
//! unless its measured growth alone is more than the disk has.

use std::collections::VecDeque;

use super::*;
use crate::build::DiskRoom;
use crate::build::room::RECHECK;

const GB: u64 = ignite_core::capacity::BYTES_PER_GB;
const START_BYTES: u64 = 30 * GB;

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

/// How many pauses one wait between two readings of the free space takes.
fn pauses_per_reading() -> usize {
    usize::try_from(RECHECK.as_millis() / super::flight::STOP_RECHECK.as_millis()).unwrap()
}

#[test]
fn a_build_waits_while_the_disk_is_short_and_starts_once_it_has_room() {
    let room = FakeRoom::new(&[Some(2), Some(START_BYTES - 1), Some(START_BYTES)]);
    let f = with_room("room-waits", false, &room);
    f.manager.hold_other_build();
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    // Two readings were short, each followed by a wait, and the third had room. A fourth, after
    // the build, measured its growth.
    assert_eq!(room.reads(), 4);
    assert_eq!(room.pauses(), 2 * pauses_per_reading());
    assert_eq!(f.launcher.builds().len(), 1);
}

#[test]
fn a_cloud_check_records_disk_admission_and_progress_separately_from_shared_builds() {
    use ignite_core::fakes::{FakeClock, FakeHub};
    use ignite_core::ids::{MachineId, SessionId, TicketId};
    use ignite_core::protocol::hub::DiskObservation;
    use ignite_core::time::Timestamp;

    use crate::steps::waited::{BuildWait, waiting_with_progress};
    use crate::steps::{Kind, Steps, Work};

    let room = FakeRoom::new(&[Some(7 * GB), Some(6 * GB), Some(20 * GB)]);
    let f = with_room("cloud-disk-record", false, &room);
    f.manager.hold_other_build();
    f.manager.seed_growth("tests", &[4 * GB, 4 * GB]);
    {
        let mut state = lock(&f.manager.state);
        let key = state.flights.keys().next().unwrap().clone();
        state.reserve(
            &key,
            super::growth::Estimate {
                bytes: 4 * GB,
                measured: Some(4 * GB),
            },
            f.dir.clone(),
            Some(7 * GB),
            true,
        );
    }

    let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
    let steps = Steps::new(clock.clone());
    let progress = FakeRoom::new(&[None, Some(3 * GB), Some(10 * GB)]);
    steps.measure_disk(move || progress.available(Path::new(".")));
    let ticket = TicketId::new("t.1").unwrap();
    let session = SessionId::new("cloud-session").unwrap();
    let work = Work {
        ticket: Some(ticket.clone()),
        session: Some(session.clone()),
        tree: Some(tree()),
        ..Work::default()
    };
    let check = steps.begin(Kind::Verb("check".to_owned()), work.clone());
    let entered = check.enter();
    check.set_step("listing checks");
    assert!(matches!(
        f.manager.ensure(&tree(), "tests", &[]),
        BuildResult::Built { .. }
    ));
    {
        let _shared = waiting_with_progress("building other tests", None, Some(BuildWait::Shared));
        clock.advance(2.0);
    }
    drop(entered);

    let hub = Arc::new(FakeHub::default());
    let cache = crate::cache::ResultCache::new(
        ignite_store::local::open_in_memory().unwrap(),
        hub.clone(),
        MachineId::new("cloud-machine").unwrap(),
        clock,
    );
    cache.record_waits_and_disk(&check.disk_test_snapshot(), "version");

    let records = hub.stored_records();
    assert_eq!(records.len(), 3);
    for record in &records {
        assert_eq!(record.ticket.as_ref(), Some(&ticket));
        assert_eq!(record.session.as_ref(), Some(&session));
        assert_eq!(record.tree, work.tree);
    }
    let disk_wait = &records[0];
    assert_eq!(disk_wait.family.as_deref(), Some("check:disk-space"));
    let Some(DiskObservation::Wait { admissions }) = &disk_wait.disk else {
        panic!("missing admission inputs");
    };
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0].free_bytes, 7 * GB);
    assert_eq!(admissions[0].predicted_growth_bytes, 5 * GB);
    assert_eq!(admissions[0].measured_growth_bytes, Some(4 * GB));
    assert_eq!(admissions[0].reserved_bytes, 4 * GB);
    assert_eq!(records[1].family.as_deref(), Some("check:shared-build"));
    assert_eq!(records[1].disk, None);
    assert_eq!(records[2].verb, "disk-sample");
    assert_eq!(records[2].family.as_deref(), Some("check"));
    assert_eq!(
        records[2].disk,
        Some(DiskObservation::Progress {
            min_free_bytes: Some(3 * GB)
        })
    );

    let steps = Steps::new(Arc::new(FakeClock::new(Timestamp::EPOCH)));
    steps.measure_disk(|| None);
    let land = steps.begin(Kind::Verb("land".to_owned()), work);
    land.set_step("rebasing");
    cache.record_waits_and_disk(&land.disk_test_snapshot(), "version");
    let records = hub.stored_records();
    assert_eq!(records[3].family.as_deref(), Some("land"));
    assert_eq!(
        records[3].disk,
        Some(DiskObservation::Progress {
            min_free_bytes: None
        })
    );
}

/// In a cloud container the one tree's outputs are under the ceiling and nothing else builds, so
/// a wait for space would never end.
#[test]
fn a_build_alone_on_its_machine_starts_on_a_short_disk() {
    let room = FakeRoom::new(&[Some(START_BYTES - 1)]);
    let f = with_room("room-alone", false, &room);
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(room.pauses(), 0);
}

/// Once the other builds end without freeing space, a waiting build stops waiting.
#[test]
fn a_waiting_build_starts_when_the_other_builds_end() {
    let room = FakeRoom::new(&[Some(1)]);
    let f = with_room("room-others-end", false, &room);
    f.manager.hold_other_build();
    let waiter = {
        let manager = Arc::clone(&f.manager);
        thread::spawn(move || manager.ensure(&tree(), "tests", &[]))
    };
    while room.pauses() == 0 {
        thread::yield_now();
    }
    f.manager.end_other_build();
    let result = waiter.join().unwrap();
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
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
    let room = FakeRoom::new(&[Some(1)]);
    let f = with_room("room-stopped", false, &room);
    f.manager.hold_other_build();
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
    assert!(f.launcher.builds().is_empty());
    // Nothing was remembered as failing, so the next request with room builds.
    room.set(&[Some(START_BYTES)]);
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

/// Gives `product` its own output directory, so that it can build beside `tests`.
fn own_outputs(f: &Fixture, product: &str) {
    let mut manifest = (*f.manager.settings.manifest.get()).clone();
    manifest.products.get_mut(product).unwrap().outputs = names(&[&format!("{product}-target")]);
    f.manager.settings.manifest.set(manifest);
}

fn spawn_ensure(f: &Fixture, product: &'static str) -> thread::JoinHandle<BuildResult> {
    let manager = Arc::clone(&f.manager);
    thread::spawn(move || manager.ensure(&tree(), product, &[]))
}

/// A product whose recent builds added little starts on a disk far under the fallback, while
/// another build runs.
#[test]
fn a_build_starts_when_its_measured_growth_fits() {
    let room = FakeRoom::new(&[Some(6 * GB)]);
    let f = with_room("room-measured", false, &room);
    f.manager.seed_growth("tests", &[4 * GB, 3 * GB]);
    f.manager.hold_other_build();
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(room.pauses(), 0);
}

/// Another product's measurements say nothing about a new product, which waits for the fallback.
#[test]
fn a_product_without_measurements_waits_for_the_fallback() {
    let room = FakeRoom::new(&[Some(6 * GB), Some(START_BYTES)]);
    let f = with_room("room-fallback", false, &room);
    f.manager.seed_growth("lint", &[4 * GB, 3 * GB]);
    f.manager.seed_growth("tests", &[GB]);
    f.manager.hold_other_build();
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(room.pauses(), pauses_per_reading());
}

/// A build over outputs already in its tree, as after a cloud checkout unpacks a build pack,
/// rebuilds only what changed, so without measurements it needs a quarter of the tree ceiling
/// free, half of [`START_BYTES`], not half the ceiling. A cold build on the same disk waits.
#[test]
fn a_build_over_present_outputs_needs_a_quarter_of_the_ceiling() {
    let room = FakeRoom::new(&[Some(START_BYTES / 2)]);
    let f = with_room("room-warm-fallback", false, &room);
    f.manager.hold_other_build();
    fs::create_dir_all(f.dir.join("target")).unwrap();
    fs::write(f.dir.join("target").join("unpacked"), "output").unwrap();
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(room.pauses(), 0);

    let cold = FakeRoom::new(&[Some(START_BYTES / 2), Some(START_BYTES)]);
    let f = with_room("room-cold-fallback", false, &cold);
    f.manager.hold_other_build();
    let result = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert_eq!(cold.pauses(), pauses_per_reading());
}

/// A running build holds its estimate in reserve, so a second build that would fit only on the
/// disk's raw free space waits, and a failed build gives its reservation back.
#[test]
fn a_failed_build_gives_back_the_room_it_reserved() {
    let room = FakeRoom::new(&[Some(12 * GB)]);
    let f = with_room("room-reserved", true, &room);
    own_outputs(&f, "lint");
    // Estimates: 5 GB for `tests` and 7.5 GB for `lint`, together more than the 12 GB free.
    f.manager.seed_growth("tests", &[4 * GB, 4 * GB]);
    f.manager.seed_growth("lint", &[6 * GB, 6 * GB]);
    f.launcher
        .with(|state| state.failing = Some((Some(1), false)));
    let tests = spawn_ensure(&f, "tests");
    f.launcher.wait_for(|state| state.active == 1);
    assert_eq!(f.manager.reserved_bytes(), 5 * GB);
    let lint = spawn_ensure(&f, "lint");
    while f.manager.waiting_for_room() == 0 {
        thread::yield_now();
    }
    assert_eq!(f.launcher.builds().len(), 1);

    f.launcher.release_one();
    let failed = tests.join().unwrap();
    assert!(matches!(failed, BuildResult::Failed { .. }), "{failed:?}");
    f.launcher
        .wait_for(|state| state.builds == 2 && state.active == 1);
    assert_eq!(f.manager.reserved_bytes(), 15 * GB / 2);
    f.launcher.release_one();
    assert!(matches!(lint.join().unwrap(), BuildResult::Failed { .. }));
    assert_eq!(f.manager.reserved_bytes(), 0);
    // A failed build is not measured.
    assert_eq!(f.manager.growth_of("tests"), [4 * GB, 4 * GB]);
}

/// Builds that wait for room cannot free any, so they never wait for each other: once the build
/// that could free space ends, one starts and the other waits only for that one.
#[test]
fn builds_waiting_for_room_do_not_wait_for_each_other() {
    let room = FakeRoom::new(&[Some(GB)]);
    let f = with_room("room-no-deadlock", false, &room);
    own_outputs(&f, "lint");
    f.manager.hold_other_build();
    let tests = spawn_ensure(&f, "tests");
    let lint = spawn_ensure(&f, "lint");
    while f.manager.waiting_for_room() < 2 {
        thread::yield_now();
    }
    f.manager.end_other_build();
    for result in [tests.join().unwrap(), lint.join().unwrap()] {
        assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    }
    assert_eq!(f.launcher.builds().len(), 2);
    assert_eq!(f.manager.reserved_bytes(), 0);
}

/// With nothing to free space, a build whose measured growth alone is more than the disk has
/// fails at once with the shortage instead of failing partway with `ENOSPC`, and is not
/// remembered as the change's failure.
#[test]
fn a_build_alone_whose_measured_growth_cannot_fit_reports_the_shortage() {
    let room = FakeRoom::new(&[Some(5 * GB)]);
    let f = with_room("room-short", false, &room);
    f.manager.seed_growth("tests", &[10 * GB, 8 * GB]);
    let result = f.manager.ensure(&tree(), "tests", &[]);
    let BuildResult::Failed { output, .. } = result else {
        panic!("{result:?}");
    };
    let text = fs::read_to_string(output).unwrap();
    assert!(text.starts_with(NOT_STARTED), "{text}");
    assert!(text.contains("needs 10.0 GB free"), "{text}");
    assert!(text.contains("free 5.0 GB more"), "{text}");
    assert!(f.launcher.builds().is_empty());
    assert_eq!(room.pauses(), 0);
    room.set(&[Some(20 * GB)]);
    let next = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(next, BuildResult::Built { .. }), "{next:?}");
}

/// A build alone records the free space it used, and a restarted manager reads it back. A build
/// beside another is not measured, because the other's writes would count as its own.
#[test]
fn a_build_alone_records_its_growth_and_one_beside_another_does_not() {
    let room = FakeRoom::new(&[Some(20 * GB), Some(14 * GB)]);
    let f = with_room("room-growth", false, &room);
    let db = f.dir.join("daemon.db");
    let manager = Arc::into_inner(f.manager).unwrap();
    let f = Fixture {
        manager: Arc::new(manager.with_store(ignite_store::local::open(&db).unwrap())),
        ..f
    };
    let built = f.manager.ensure(&tree(), "tests", &[]);
    assert!(matches!(built, BuildResult::Built { .. }), "{built:?}");
    assert_eq!(f.manager.growth_of("tests"), [6 * GB]);

    f.manager.seed_growth("lint", &[GB, GB]);
    f.manager.hold_other_build();
    room.set(&[Some(20 * GB), Some(10 * GB)]);
    let beside = f.manager.ensure(&tree(), "lint", &[]);
    assert!(matches!(beside, BuildResult::Built { .. }), "{beside:?}");
    assert_eq!(f.manager.growth_of("lint"), [GB, GB]);

    let restarted = manager_in(f.dir.clone(), Arc::clone(&f.git), false);
    let manager = Arc::into_inner(restarted.manager).unwrap();
    let manager = manager.with_store(ignite_store::local::open(&db).unwrap());
    assert_eq!(manager.growth_of("tests"), [6 * GB]);
}

/// On a lone tree below the disk threshold, the daemon cleans the tree's own reclaimable outputs
/// (incremental caches and replaced builds) and proceeds without waiting, or fails at once naming
/// the space needed if measured growth still cannot fit.
#[test]
fn a_lone_tree_below_disk_threshold_reclaims_outputs_and_proceeds_or_fails_at_once() {
    let trees = crate::trees::tests::Fixture::new(1, 1);
    let lease = trees.lease("T.1", false);
    let incremental = lease.path.join("target/debug/incremental/crate-a");
    fs::create_dir_all(&incremental).unwrap();
    fs::create_dir_all(lease.path.join("target/debug/.fingerprint")).unwrap();
    let cache_file = incremental.join("cache.bin");
    fs::write(&cache_file, vec![b'x'; 4096]).unwrap();

    let room = FakeRoom::new(&[Some(10 * GB), Some(25 * GB)]);
    let git = fixture("room-lone-reclaim-inputs", false).git;
    let mut f = manager_in(lease.path.clone(), git, false);
    let manager = Arc::try_unwrap(f.manager).ok().unwrap();
    f.manager = Arc::new(manager.with_room(Arc::clone(&room) as Arc<dyn DiskRoom>));
    f.manager.attach_trees(&trees.trees);

    let result = f.manager.ensure(&lease.tree, "tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert!(
        !cache_file.exists(),
        "incremental cache should be reclaimed"
    );
    assert_eq!(room.pauses(), 0);

    // If measured growth still exceeds free space even after reclaiming, fail at once without
    // waiting.
    f.manager.seed_growth("lint", &[12 * GB, 10 * GB]);
    room.set(&[Some(5 * GB)]);
    let failed = f.manager.ensure(&lease.tree, "lint", &[]);
    let BuildResult::Failed { output, .. } = failed else {
        panic!("{failed:?}");
    };
    let text = fs::read_to_string(output).unwrap();
    assert!(text.starts_with(NOT_STARTED), "{text}");
    assert!(text.contains("needs 12.0 GB free"), "{text}");
    assert!(text.contains("free 7.0 GB more"), "{text}");
    assert_eq!(room.pauses(), 0);
}

/// A scratch volume whose free space increases only after the clippy cache is removed. One
/// fixture KiB represents one GB on the container, so the regression uses real files cheaply.
struct CloudScratch {
    checkout: PathBuf,
    clippy_output: PathBuf,
}

impl DiskRoom for CloudScratch {
    fn available(&self, path: &Path) -> Option<u64> {
        assert_eq!(path, self.checkout);
        let clippy_bytes = fs::metadata(&self.clippy_output).map_or(0, |file| file.len());
        Some(5_053_767_680 + (3072 - clippy_bytes) * GB / 1024)
    }

    fn pause(&self, _: std::time::Duration) {
        panic!("there is no other build that can free space");
    }
}

#[test]
fn cloud_rust_tests_reclaim_an_idle_clippy_cache_but_preserve_outputs_in_use() {
    let trees = crate::trees::tests::Fixture::checkout_only(1);
    let lease = trees.lease("T.1", false);
    let live = lease.path.join("target/debug/deps/test-current");
    fs::create_dir_all(live.parent().unwrap()).unwrap();
    fs::write(&live, "test binary").unwrap();
    let clippy_output = lease
        .path
        .join("target/clippy/debug/deps/lib-current.rmeta");
    fs::create_dir_all(clippy_output.parent().unwrap()).unwrap();
    fs::write(&clippy_output, [1; 3072]).unwrap();
    trees
        .trees
        .config()
        .compiled_outputs
        .set(["target".to_owned(), "target/clippy".to_owned()].into());

    let room = Arc::new(CloudScratch {
        checkout: lease.path.clone(),
        clippy_output: clippy_output.clone(),
    });
    let new_manager = || {
        let git = fixture("cloud-rust-room-inputs", false).git;
        let f = manager_in_tree(lease.tree.clone(), lease.path.clone(), git, false);
        let manager = Arc::try_unwrap(f.manager).ok().unwrap();
        let mut manifest = manager.settings.manifest.get().as_ref().clone();
        let rust_tests = manifest.products.remove("tests").unwrap();
        manifest
            .products
            .insert("rust-tests".to_owned(), rust_tests);
        manager.settings.manifest.set(manifest);
        manager.seed_growth("rust-tests", &[6 * GB, 5 * GB]);
        manager.attach_trees(&trees.trees);
        manager.with_room(room.clone())
    };
    let baseline = new_manager();
    let assert_short = |manager: &BuildManager| {
        let result = manager.ensure(&lease.tree, "rust-tests", &[]);
        let BuildResult::Failed { output, .. } = result else {
            panic!("{result:?}");
        };
        let text = fs::read_to_string(output).unwrap();
        assert!(text.starts_with(NOT_STARTED), "{text}");
        assert!(text.contains("needs 6.0 GB free"), "{text}");
        assert!(text.contains("free 0.9 GB more"), "{text}");
    };
    assert_short(&baseline);
    assert_eq!(room.available(&lease.path), Some(5_053_767_680));

    let with_reclaim = || {
        new_manager().with_room_outputs(BTreeMap::from([(
            "rust-tests".to_owned(),
            vec!["target".to_owned(), "target/clippy".to_owned()],
        )]))
    };
    let manager = with_reclaim();
    // A check already using the Clippy output keeps the shared command lock until it exits.
    let lock = crate::trees::command_lock(&lease.path).unwrap();
    lock.lock_shared().unwrap();
    assert_short(&manager);
    assert!(clippy_output.is_file());
    assert_eq!(lock.metadata().unwrap().len(), 0);
    drop(lock);

    let result = manager.ensure(&lease.tree, "rust-tests", &[]);
    assert!(matches!(result, BuildResult::Built { .. }), "{result:?}");
    assert!(!clippy_output.exists());
    assert_eq!(fs::read_to_string(&live).unwrap(), "test binary");
    assert_eq!(room.available(&lease.path), Some(8_053_767_680));
    assert_eq!(
        crate::trees::command_lock(&lease.path)
            .unwrap()
            .metadata()
            .unwrap()
            .len(),
        1
    );

    // The tree now has nothing expendable. Another build whose measured growth cannot fit
    // reports the actual shortfall instead of discarding the remaining test output.
    let harder_build = with_reclaim();
    harder_build.seed_growth("rust-tests", &[9 * GB]);
    let result = harder_build.ensure(&lease.tree, "rust-tests", &[]);
    let BuildResult::Failed { output, .. } = result else {
        panic!("{result:?}");
    };
    let text = fs::read_to_string(output).unwrap();
    assert!(text.contains("needs 9.0 GB free"), "{text}");
    assert!(text.contains("free 0.9 GB more"), "{text}");
    assert!(live.is_file());
}
