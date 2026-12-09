//! Seeding a compiling ticket's tree from a tree whose build is nearer the tip.

use std::fs::File;
use std::time::{Duration, SystemTime};

use super::*;

/// A Cargo target directory at `out` in `tree`: one unit whose dependency file names a file of
/// the tree by its full path, and one build script whose output names one.
pub(super) fn fake_target(tree: &Path) {
    let root = tree.to_string_lossy().into_owned();
    let path = format!("{root}/a.txt");
    let mut dep = 1u32.to_le_bytes().to_vec();
    dep.push(2);
    dep.extend_from_slice(&u32::try_from(path.len()).unwrap().to_le_bytes());
    dep.extend_from_slice(path.as_bytes());
    let profile = tree.join("out/debug");
    fs::create_dir_all(profile.join(".fingerprint/foo-1")).unwrap();
    fs::write(profile.join(".fingerprint/foo-1/dep-lib-foo"), dep).unwrap();
    write(
        &profile,
        "build/foo-2/output",
        &format!("cargo:rerun-if-changed={path}\n"),
    );
    write(&profile, "deps/libfoo-1.rlib", "compiled");
    write(&profile, ".cargo-lock", "");
}

#[test]
fn a_newly_created_tree_seeds_from_a_leased_donor() {
    if !copies_are_clones_here() {
        return;
    }
    let mut f = Fixture::new(0, 1);
    let mut config = f.trees.config().clone();
    config.ticket_tree_ceiling = 2;
    f.trees = Trees::new(
        config,
        open_in_memory().unwrap(),
        f.clock.clone(),
        f.builds.clone(),
    )
    .with_tree_records(
        ignite_core::ids::MachineId::new("test-host").unwrap(),
        "test-version".to_owned(),
        None,
    );

    let donor = f.lease("T.1", false);
    fake_target(&donor.path);
    f.trees.record_build(&donor.tree, &f.tip()).unwrap();
    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree, id("tree-02"));
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/libfoo-1.rlib")).unwrap(),
        "compiled"
    );
    let hub = ignite_core::fakes::FakeHub::default();
    crate::outbox::flush(&f.trees.lock().db, &hub).unwrap();
    let records = hub.stored_records();
    let seed = records.last().unwrap();
    assert_eq!(seed.verb, "seed");
    assert_eq!(seed.family.as_deref(), Some("clone"));
    assert_eq!(seed.tree.as_ref(), Some(&lease.tree));
    assert_eq!(seed.commit.as_ref(), Some(&f.tip()));
}

pub(super) fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

pub(super) fn set_time(path: &Path, time: SystemTime) {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

/// Whether copies in the temporary directory, where every fixture is, are clones, which seeding
/// needs. On Windows that is a Dev Drive (`ReFS`); a test that needs it passes there and is
/// skipped elsewhere, with a line that says so.
pub(super) fn copies_are_clones_here() -> bool {
    use ignite_os::clones::Clones as _;
    let here = ignite_os::Native.copies_are_clones(&ignite_core::test_files::temp_dir());
    if !here {
        eprintln!("skipped: copies in the temporary directory are not clones");
    }
    here
}

/// tree-01 last built a commit behind the tip; tree-02, leased to another ticket, holds a build
/// at the tip. Returns the fixture and tree-02's path.
fn donor_at_the_tip() -> (Fixture, PathBuf) {
    let f = Fixture::new(2, 2);
    f.trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    let other = f.lease("T.1", false);
    assert_eq!(other.tree.as_str(), "tree-02");
    fake_target(&other.path);
    f.trees.record_build(&other.tree, &f.tip()).unwrap();
    (f, other.path)
}

#[test]
fn a_compiling_lease_starts_from_a_copy_of_the_build_nearest_the_tip() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, donor) = donor_at_the_tip();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    // `.gitignore` is the same in both trees; `a.txt` is edited in the donor and not committed.
    set_time(&donor.join(".gitignore"), old);
    write(&donor, "a.txt", "edited\n");
    set_time(&donor.join("a.txt"), old);
    let own = f.repo.join(".worktrees/tree-01");
    write(&own, "out/debug/.fingerprint/stale-9/lib-stale", "0");

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    let profile = lease.path.join("out/debug");
    assert_eq!(
        fs::read_to_string(profile.join("deps/libfoo-1.rlib")).unwrap(),
        "compiled"
    );
    assert!(
        !profile.join(".fingerprint/stale-9").exists(),
        "its own units are replaced"
    );
    let path = format!("{}/a.txt", lease.path.to_string_lossy());
    let dep = fs::read(profile.join(".fingerprint/foo-1/dep-lib-foo")).unwrap();
    assert_eq!(
        &dep[5..9],
        &u32::try_from(path.len()).unwrap().to_le_bytes()
    );
    assert_eq!(&dep[9..], path.as_bytes());
    assert_eq!(
        fs::read_to_string(profile.join("build/foo-2/output")).unwrap(),
        format!("cargo:rerun-if-changed={path}\n")
    );
    assert_eq!(modified(&lease.path.join(".gitignore")), old);
    assert!(
        modified(&lease.path.join("a.txt")) > old,
        "a file that differs is touched"
    );
    let built = f.trees.status().unwrap().trees;
    let built = built.iter().find(|t| t.tree.as_str() == "tree-01").unwrap();
    assert_eq!(built.built_commit.as_deref(), Some(f.tip().as_str()));
}

/// A tree that never built a product another tree holds would pass it on to be built cold, so
/// a donor that holds every product is taken although another is nearer the tip. The seeded
/// tree then holds what its donor held, so it can be a donor in turn.
#[test]
fn a_donor_holding_every_product_is_preferred_to_one_nearer_the_tip() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, _) = donor_at_the_tip();
    let landing = f.repo.join(".worktrees/landing-1");
    fake_target(&landing);
    write(&landing, "out/debug/deps/marker", "landing-1");
    f.trees
        .record_build(&id("landing-1"), &f.commits[0])
        .unwrap();
    f.builds.hold(&id("tree-02"), "bin");
    f.builds.hold(&id("landing-1"), "bin");
    f.builds.hold(&id("landing-1"), "lint");

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "landing-1"
    );
    let held = f.builds.held_in(&lease.tree, &[]);
    assert_eq!(held.into_iter().collect::<Vec<_>>(), ["bin", "lint"]);
}

/// A leased tree's build was made from its ticket's edits, which the commit its row records
/// does not show. Its uncommitted files count as differing from the tip, so a free tree built a
/// commit behind the tip, with fewer files differing, is taken instead.
#[test]
fn a_leased_donor_whose_ticket_changed_more_files_is_passed_over() {
    if !copies_are_clones_here() {
        return;
    }
    let f = Fixture::new(2, 3);
    f.trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    let other = f.lease("T.1", false);
    assert_eq!(other.tree.as_str(), "tree-02");
    fake_target(&other.path);
    f.trees.record_build(&other.tree, &f.tip()).unwrap();
    for n in 0..3 {
        write(&other.path, &format!("new-{n}.txt"), "edited\n");
    }
    let landing = f.repo.join(".worktrees/landing-1");
    fake_target(&landing);
    write(&landing, "out/debug/deps/marker", "landing-1");
    f.trees
        .record_build(&id("landing-1"), &f.commits[1])
        .unwrap();

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "landing-1"
    );
}

#[test]
fn a_donor_whose_cargo_lock_is_held_is_passed_over() {
    let (f, donor) = donor_at_the_tip();
    let lock = File::open(donor.join("out/debug/.cargo-lock")).unwrap();
    lock.try_lock().unwrap();
    let own = f.repo.join(".worktrees/tree-01");
    write(&own, "out/debug/.fingerprint/mine-1/lib-mine", "0");

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert!(lease.path.join("out/debug/.fingerprint/mine-1").exists());
    assert!(!lease.path.join("out/debug/deps/libfoo-1.rlib").exists());
}

/// The session's own commands build in its tree without waiting for the seed. A seed that
/// deleted the tree's target directories under such a build made it fail on missing files, so a
/// build holding Cargo's lock in the leased tree when the copy is ready keeps the tree's own
/// build, and the copy made beside the tree is deleted.
#[test]
fn a_build_running_in_the_leased_tree_keeps_its_own_build() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, _donor) = donor_at_the_tip();
    let own = f.repo.join(".worktrees/tree-01");
    write(&own, "out/debug/.fingerprint/mine-1/lib-mine", "0");
    write(&own, "out/debug/.cargo-lock", "");
    let lock = File::open(own.join("out/debug/.cargo-lock")).unwrap();
    lock.try_lock().unwrap();

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.path, own);
    assert!(own.join("out/debug/.fingerprint/mine-1").exists());
    assert!(!own.join("out/debug/deps/libfoo-1.rlib").exists());
    assert!(!f.repo.join(".worktrees/.tree-01.seeding").exists());
}

/// Once the copy replaces the tree's target directories, the copy made beside the tree is gone
/// and the tree's own build with it.
#[test]
fn a_seed_swaps_in_the_copy_and_leaves_nothing_beside_the_tree() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, _donor) = donor_at_the_tip();
    let own = f.repo.join(".worktrees/tree-01");
    write(&own, "out/debug/.fingerprint/mine-1/lib-mine", "0");

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert!(own.join("out/debug/deps/libfoo-1.rlib").exists());
    assert!(!own.join("out/debug/.fingerprint/mine-1").exists());
    assert!(!f.repo.join(".worktrees/.tree-01.seeding").exists());
}

/// Builds that note, when a tree's builds are forgotten, whether its `out` directory was still
/// there: a tree's builds must be forgotten before its build directories are deleted, or a
/// restart partway through the deletion leaves the record of builds whose files are gone.
struct Watching {
    root: PathBuf,
    forgotten: std::sync::Mutex<Vec<(TreeId, bool)>>,
}

impl ignite_core::traits::Builds for Watching {
    fn ensure(
        &self,
        _tree: &TreeId,
        _product: &str,
        _packages: &[String],
    ) -> ignite_core::traits::BuildResult {
        ignite_core::traits::BuildResult::Current
    }

    fn forget(&self, tree: &TreeId) {
        let out = self.root.join(tree.as_str()).join("out");
        self.forgotten
            .lock()
            .unwrap()
            .push((tree.clone(), out.exists()));
    }
}

/// The fixture trees over a new database and using the given build manager.
pub(super) fn trees_with(f: &Fixture, builds: Arc<dyn ignite_core::traits::Builds>) -> Trees {
    let trees = Trees::new(
        f.trees.config().clone(),
        open_in_memory().unwrap(),
        Arc::new(FakeClock::new(
            Timestamp::parse("2026-11-18T00:00:00.000Z").unwrap(),
        )),
        builds,
    );
    trees.setup(&f.tip()).unwrap();
    trees
}

fn watching(f: &Fixture) -> Arc<Watching> {
    Arc::new(Watching {
        root: f.repo.join(".worktrees"),
        forgotten: std::sync::Mutex::default(),
    })
}

/// Seeding forgets the leased tree's builds before it replaces the tree's target directories,
/// so that a copy that fails partway, which deletes them, leaves no record of them either.
#[test]
fn a_seeded_tree_is_forgotten_before_its_own_build_is_replaced() {
    if !copies_are_clones_here() {
        return;
    }
    let f = Fixture::new(2, 2);
    let builds = watching(&f);
    let trees = trees_with(&f, builds.clone());
    trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    let other = match trees.lease(f.request("T.1", false)).unwrap() {
        Lease::Ready(lease) => lease,
        Lease::Waiting(waiter) => panic!("{}", waiter.reason()),
    };
    fake_target(&other.path);
    trees.record_build(&other.tree, &f.tip()).unwrap();
    write(
        &f.repo.join(".worktrees/tree-01"),
        "out/debug/.fingerprint/mine-1/lib-mine",
        "0",
    );

    let lease = match trees.lease(f.request("T.2", true)).unwrap() {
        Lease::Ready(lease) => lease,
        Lease::Waiting(waiter) => panic!("{}", waiter.reason()),
    };
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert!(lease.path.join("out/debug/deps/libfoo-1.rlib").exists());
    assert_eq!(*builds.forgotten.lock().unwrap(), [(id("tree-01"), true)]);
}

/// Builds whose `forget`, which the seed calls partway through the copy, waits while `held`
/// is set, and that record each call in order.
#[derive(Default)]
pub(super) struct Held {
    /// Whether `forget` waits, and every call so far.
    state: std::sync::Mutex<(bool, Vec<String>)>,
    changed: std::sync::Condvar,
}

impl Held {
    pub(super) fn set_held(&self, held: bool) {
        self.state.lock().unwrap().0 = held;
        self.changed.notify_all();
    }

    fn record(&self, call: String) -> std::sync::MutexGuard<'_, (bool, Vec<String>)> {
        let mut state = self.state.lock().unwrap();
        state.1.push(call);
        self.changed.notify_all();
        state
    }

    /// Waits, without a timeout, until `call` has been made.
    pub(super) fn until_called(&self, call: &str) -> Vec<String> {
        let mut state = self.state.lock().unwrap();
        while !state.1.iter().any(|c| c == call) {
            state = self.changed.wait(state).unwrap();
        }
        state.1.clone()
    }
}

impl ignite_core::traits::Builds for Held {
    fn ensure(
        &self,
        tree: &TreeId,
        product: &str,
        _packages: &[String],
    ) -> ignite_core::traits::BuildResult {
        drop(self.record(format!("ensure {product} in {tree}")));
        ignite_core::traits::BuildResult::Current
    }

    fn forget(&self, tree: &TreeId) {
        let mut state = self.record(format!("forget {tree}"));
        while state.0 {
            state = self.changed.wait(state).unwrap();
        }
    }
}

/// A compiling lease returns while its tree is still being seeded, and the copy runs on the
/// thread that prebuilds the tree afterwards. A build asked for during the copy waits for it and
/// names the donor.
#[test]
fn a_compiling_lease_returns_before_its_seed_and_a_build_waits_for_the_seed() {
    if !copies_are_clones_here() {
        return;
    }
    let f = Fixture::new(2, 2);
    let builds = Arc::new(Held::default());
    let trees = trees_with(&f, builds.clone());
    trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    let other = match trees.lease(f.request("T.1", false)).unwrap() {
        Lease::Ready(lease) => lease,
        Lease::Waiting(waiter) => panic!("{}", waiter.reason()),
    };
    fake_target(&other.path);
    trees.record_build(&other.tree, &f.tip()).unwrap();
    builds.set_held(true);

    let lease = match trees.lease(f.request("T.2", true)).unwrap() {
        Lease::Ready(lease) => lease,
        Lease::Waiting(waiter) => panic!("{}", waiter.reason()),
    };

    // The seed is held partway, after the lease returned.
    assert_eq!(lease.tree.as_str(), "tree-01");
    builds.until_called("forget tree-01");
    let steps = crate::steps::Steps::new(Arc::new(ignite_core::time::SystemClock));
    let work = steps.begin(
        crate::steps::Kind::Verb("test".to_owned()),
        crate::steps::Work::default(),
    );
    let waiter = {
        let (path, work) = (lease.path.clone(), Arc::clone(&work));
        std::thread::spawn(move || {
            let _entered = work.enter();
            super::super::wait_until_seeded(&path)
        })
    };
    while work.waits().is_empty() {
        assert!(!waiter.is_finished(), "{:?}", waiter.join());
        std::thread::yield_now();
    }
    assert_eq!(
        work.waits(),
        ["tree-01's build directories to be copied from tree-02"]
    );

    builds.set_held(false);

    waiter.join().unwrap().unwrap();
    assert!(lease.path.join("out/debug/deps/libfoo-1.rlib").exists());
    let calls = builds.until_called("ensure bin in tree-01");
    assert_eq!(calls, ["forget tree-01", "ensure bin in tree-01"]);
}

/// Cargo leaves some outputs read-only. The seed copy keeps that mode, and used to fail with
/// "Permission denied" on macOS when it opened the copy for writing to set its modification time.
#[test]
fn a_read_only_file_is_copied_with_its_modification_time() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-readonly-copy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (from, to) = (dir.join("from"), dir.join("to"));
    fs::create_dir_all(&from).unwrap();
    let file = from.join("output");
    fs::write(&file, "compiled").unwrap();
    let earlier = SystemTime::now() - Duration::from_secs(3600);
    set_time(&file, earlier);
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();

    crate::trees::seed::clone_dir(&from, &to).unwrap();

    assert_eq!(modified(&to.join("output")), earlier);
    assert!(
        fs::metadata(to.join("output"))
            .unwrap()
            .permissions()
            .readonly()
    );
    // Remove the read-only files' directory last; deleting needs only the directory's rights.
    fs::remove_dir_all(&dir).unwrap();
}

/// Under load most leased trees are building, and a seed whose best donor held Cargo's lock
/// ended without a copy. It goes on to the next donor.
#[test]
fn a_seed_whose_best_donor_is_building_copies_the_next() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, donor) = donor_at_the_tip();
    let lock = File::open(donor.join("out/debug/.cargo-lock")).unwrap();
    lock.try_lock().unwrap();
    let landing = f.repo.join(".worktrees/landing-1");
    fake_target(&landing);
    write(&landing, "out/debug/deps/marker", "landing-1");
    f.trees.record_build(&id("landing-1"), &f.tip()).unwrap();
    // tree-02 holds a product the others lack, so it ranks first.
    f.builds.hold(&id("tree-02"), "bin");

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "landing-1"
    );
}

/// A release restarted the daemon seconds after a lease started its seed, the seed died with
/// the old daemon, and the ticket's first test compiled every crate from nothing. The seed
/// directory beside the tree outlives the daemon, and the next daemon starts that seed again.
#[test]
fn a_seed_a_restart_cut_short_is_started_again() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, _donor) = donor_at_the_tip();
    // A lease that started no seed stands for one whose seed died with its daemon.
    let lease = f.lease("T.2", false);
    assert_eq!(lease.tree.as_str(), "tree-01");
    let marker = f.repo.join(".worktrees/.tree-01.seeding");
    fs::create_dir_all(marker.join("new/out")).unwrap();
    let other = f.repo.join(".worktrees/.landing-1.seeding");
    fs::create_dir_all(&other).unwrap();

    assert_eq!(f.trees.resume_seeds().unwrap(), [id("tree-01")]);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert!(lease.path.join("out/debug/deps/libfoo-1.rlib").exists());
    assert!(!marker.exists());
    assert!(
        !other.exists(),
        "a tree not leased to a ticket is not seeded"
    );
}

/// A ticket tree leased without a seed and holding no build, as a ticket's tree whose target
/// directory the build ceiling cleared, and a free landing tree that holds a build at the tip.
/// Returns the fixture and the ticket tree's lease.
fn bare_ticket_tree_beside_a_warm_landing_tree() -> (Fixture, TreeLease) {
    let f = Fixture::new(1, 2);
    let lease = f.lease("T.1", false);
    let landing = f.repo.join(".worktrees/landing-1");
    fake_target(&landing);
    write(&landing, "out/debug/deps/marker", "landing-1");
    f.trees.record_build(&id("landing-1"), &f.tip()).unwrap();
    f.builds.hold(&id("landing-1"), "bin");
    (f, lease)
}

/// A landing's gate needed a product its ticket tree never built and compiled it from nothing,
/// while a free tree held a build of it at the commit the gate judged. The gate's seed copies
/// that build in first.
#[test]
fn a_gate_in_a_tree_without_a_build_starts_from_a_warmer_tree() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, lease) = bare_ticket_tree_beside_a_warm_landing_tree();

    let seeded = f
        .trees
        .seed_for_gate(&lease.tree, &f.commits[0], &f.tip())
        .unwrap();

    assert_eq!(seeded.donor, id("landing-1"));
    assert_eq!(seeded.dirs, ["out"]);
    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "landing-1"
    );
    let held = f.builds.held_in(&lease.tree, &[]);
    assert_eq!(held.into_iter().collect::<Vec<_>>(), ["bin"]);
    assert!(!f.repo.join(".worktrees/.tree-01.seeding").exists());
}

/// A ticket tree whose own build matches the commit the gate judges and holds every product
/// keeps its build: a donor as warm leaves no less to compile.
#[test]
fn a_gate_in_a_tree_as_warm_as_every_donor_keeps_its_own_build() {
    if !copies_are_clones_here() {
        return;
    }
    let (f, lease) = bare_ticket_tree_beside_a_warm_landing_tree();
    fake_target(&lease.path);
    write(&lease.path, "out/debug/deps/marker", "own");
    f.builds.hold(&lease.tree, "bin");

    assert_eq!(f.trees.seed_for_gate(&lease.tree, &f.tip(), &f.tip()), None);

    assert_eq!(
        fs::read_to_string(lease.path.join("out/debug/deps/marker")).unwrap(),
        "own"
    );
}

/// Where copies are not clones, a copy would write every byte of the donor's build again, so
/// the gate's seed leaves the tree as it is.
#[test]
fn a_gate_where_copies_are_not_clones_seeds_nothing() {
    use ignite_os::clones::Clones as _;
    if ignite_os::Native.copies_are_clones(&ignite_core::test_files::temp_dir()) {
        eprintln!("skipped: copies in the temporary directory are clones");
        return;
    }
    let (f, lease) = bare_ticket_tree_beside_a_warm_landing_tree();

    assert_eq!(
        f.trees.seed_for_gate(&lease.tree, &f.commits[0], &f.tip()),
        None
    );

    assert!(!lease.path.join("out").exists());
}

fn fake_target_at(tree: &Path, dir: &str, marker: &str) {
    let profile = tree.join(dir).join("debug");
    fs::create_dir_all(profile.join(".fingerprint/foo-1")).unwrap();
    write(&profile, "deps/marker", marker);
    write(&profile, ".cargo-lock", "");
}

/// Sets up a fixture with two workspaces: `lib` (self-contained) and `app` (depending on
/// `../lib`), committed on the tip, with both target directories in `keep`.
fn multi_workspace_fixture() -> Fixture {
    let mut f = Fixture::new(2, 2);
    write(&f.seed, ".gitignore", "out/\nlib/target/\napp/target/\n");
    write(&f.seed, "lib/Cargo.toml", "[package]\nname = \"lib\"\n");
    write(
        &f.seed,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\n[dependencies]\nlib = { path = \"../lib\" }\n",
    );
    let tip = commit_all(&f.seed, "workspaces");
    git(&f.seed, &["push", "--quiet", "origin", "main"]);
    git(&f.repo, &["fetch", "--quiet", "origin"]);
    f.commits.push(tip);
    f.trees
        .config()
        .keep
        .set(["lib/target".to_owned(), "app/target".to_owned()].into());
    f.trees.record_build(&id("tree-01"), &f.commits[0]).unwrap();
    f
}

#[test]
fn a_warm_workspace_with_external_path_deps_is_not_overwritten_by_seeding() {
    if !copies_are_clones_here() {
        return;
    }
    let f = multi_workspace_fixture();
    let own = f.repo.join(".worktrees/tree-01");
    fake_target_at(&own, "lib/target", "own-lib");
    fake_target_at(&own, "app/target", "own-app");

    let donor = f.lease("T.1", false);
    assert_eq!(donor.tree.as_str(), "tree-02");
    fake_target_at(&donor.path, "lib/target", "donor-lib");
    fake_target_at(&donor.path, "app/target", "donor-app");
    f.trees.record_build(&donor.tree, &f.tip()).unwrap();

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("app/target/debug/deps/marker")).unwrap(),
        "own-app"
    );
    assert_eq!(
        fs::read_to_string(lease.path.join("lib/target/debug/deps/marker")).unwrap(),
        "own-lib"
    );
    assert_eq!(
        f.trees.seed_for_gate(&lease.tree, &f.commits[0], &f.tip()),
        None
    );
}

#[test]
fn a_fresh_tree_still_seeds_a_workspace_with_external_path_deps() {
    if !copies_are_clones_here() {
        return;
    }
    let f = multi_workspace_fixture();
    let donor = f.lease("T.1", false);
    assert_eq!(donor.tree.as_str(), "tree-02");
    fake_target_at(&donor.path, "lib/target", "donor-lib");
    fake_target_at(&donor.path, "app/target", "donor-app");
    f.trees.record_build(&donor.tree, &f.tip()).unwrap();

    // tree-01 has neither target directory yet, so seeding still copies both for registry crates.
    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("app/target/debug/deps/marker")).unwrap(),
        "donor-app"
    );
    assert_eq!(
        fs::read_to_string(lease.path.join("lib/target/debug/deps/marker")).unwrap(),
        "donor-lib"
    );
}

#[test]
fn a_tree_with_a_path_bound_workspace_copies_only_missing_target_dirs() {
    if !copies_are_clones_here() {
        return;
    }
    let f = multi_workspace_fixture();
    let own = f.repo.join(".worktrees/tree-01");
    // tree-01 already holds the path-bound app target, but is missing lib/target.
    fake_target_at(&own, "app/target", "own-app");

    let donor = f.lease("T.1", false);
    assert_eq!(donor.tree.as_str(), "tree-02");
    fake_target_at(&donor.path, "lib/target", "donor-lib");
    fake_target_at(&donor.path, "app/target", "donor-app");
    f.trees.record_build(&donor.tree, &f.tip()).unwrap();

    let lease = f.lease("T.2", true);
    super::super::wait_until_seeded(&lease.path).unwrap();

    assert_eq!(lease.tree.as_str(), "tree-01");
    assert_eq!(
        fs::read_to_string(lease.path.join("app/target/debug/deps/marker")).unwrap(),
        "own-app",
        "existing path-bound target directory is preserved"
    );
    assert_eq!(
        fs::read_to_string(lease.path.join("lib/target/debug/deps/marker")).unwrap(),
        "donor-lib",
        "missing target directory is copied from the donor"
    );
}

/// Stale `.discarded.*` seed directories left behind when a background deletion failed are
/// reclaimed by periodic tree upkeep without disturbing active `.seeding` markers or trees.
#[test]
fn periodic_sweep_removes_stale_discarded_seed_directories() {
    let f = Fixture::new(1, 1);
    let root = f.trees.root();
    let stale = root.join(".discarded.tree-01.seeding-1796446119537232000");
    write(&stale, "old/out/debug/deps/libfoo.rlib", "stale");
    let active = root.join(".tree-01.seeding");
    fs::create_dir_all(&active).unwrap();

    let started = f.trees.sweep_discarded_with_handles();
    let paths: Vec<_> = started.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(paths, vec![stale.clone()]);
    for (_, handle) in started {
        handle.join().unwrap();
    }

    assert!(
        !stale.exists(),
        "stale discarded directory should be deleted"
    );
    assert!(active.exists(), "active seeding marker must not be swept");
    assert!(f.trees.sweep_discarded_with_handles().is_empty());
}
