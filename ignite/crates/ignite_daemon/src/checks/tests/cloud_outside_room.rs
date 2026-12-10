//! Disk admission for two build products beside a materialized, idle outside cache.

use ignite_core::config::OutsideCache;
use ignite_core::protocol::hub::RunStage;

use super::*;

// The Clippy refusal had the lower free reading. The Rust refusal had 53,248 more bytes.
const INITIAL_FREE: u64 = 1_259_974_656;
const CLIPPY_GROWTH: u64 = 3_832_975_360;
const TEST_GROWTH: u64 = 3_312_054_272;
// Unpacked size from the published pack. The files themselves stay small in the fixture.
const OUTSIDE_BYTES: u64 = 2_693_637_598;
const CLIPPY_BYTES: u64 = 2_380_758_364;
const LINT: &str = "lint:all";
const TEST: &str = "rust:tests";

const CLIPPY: &str = r#"
[product.clippy]
build = "make clippy"
compiles = true
inputs = ["src"]
outputs = ["target/clippy"]
"#;

struct MeasuredScratch {
    outside: PathBuf,
    clippy: PathBuf,
}

impl DiskRoom for MeasuredScratch {
    fn available(&self, _: &Path) -> Option<u64> {
        Some(
            INITIAL_FREE
                + if self.outside.exists() {
                    0
                } else {
                    OUTSIDE_BYTES
                }
                + if self.clippy.exists() {
                    0
                } else {
                    CLIPPY_BYTES
                },
        )
    }

    fn pause(&self, _: Duration) {
        std::thread::yield_now();
    }
}

fn run_gate(
    world: &World,
    tree: &TreeId,
    trees: &crate::trees::Trees,
    path: &Path,
    room: Arc<MeasuredScratch>,
) -> GateRun {
    let builds = BuildManager::new(
        BuildSettings {
            manifest: world.checks.settings.manifest.clone().into(),
            checks: world.ctx.config.repository.checks.clone(),
            records: world.dir.join("build-records"),
            cores: 1,
            class: Class::Land,
            ignite: world.checks.settings.ignite_exe.clone(),
            shims: world.checks.settings.shims.clone(),
        },
        world.launcher.clone(),
        world.git.clone(),
        Arc::new(FakeTrees::new(path, &["src/a.py"])),
    )
    .with_room(room.clone())
    .with_room_outputs(BTreeMap::from([(
        "rust-tests".to_owned(),
        vec!["target/clippy".to_owned()],
    )]));
    builds.attach_trees(trees);
    builds.seed_growth("clippy", &[CLIPPY_GROWTH; 2]);
    builds.seed_growth("rust-tests", &[TEST_GROWTH; 2]);
    let ctx = Context {
        builds: Arc::new(builds),
        ..world.ctx.clone()
    };
    let checks = daemon(
        world,
        ignite_store::local::open_in_memory().unwrap(),
        FakeTrees::new(path, &["src/a.py"]),
    );
    let steps = Steps::new(ctx.clock.clone());
    let scratch = path.to_path_buf();
    steps.measure_disk(move || room.available(&scratch));
    let activity = steps.begin(Kind::Verb("land".to_owned()), Work::default());
    let _entered = activity.enter();
    let gate = checks.gate(
        &ctx,
        tree,
        &RunOptions {
            verb: "land".to_owned(),
            class: Class::Land,
            stage: RunStage::Gate,
            ..options(false)
        },
    );
    checks
        .cache
        .record_waits_and_disk(&activity.disk_test_snapshot(), "version");
    gate
}

#[test]
fn a_mixed_cloud_gate_recovers_the_idle_outside_cache_and_runs_both_builds() {
    let manifest = format!("{MIXED_GATE}{CLIPPY}").replace(
        "always = true\nbuilds = true",
        "always = true\nbuilds = true\nlist_needs = []\nneeds = [\"clippy\"]",
    );
    let world = world(&manifest, &["src/a.py"], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() =
        format!("{{\"check\":\"{LINT}\"}}\n{{\"check\":\"{TEST}\"}}\n");
    let fixture = crate::trees::tests::Fixture::checkout_only(1);
    let tree = fixture.lease("T.1", false).tree;
    let path = &fixture.repo;
    let trees = &fixture.trees;
    trees
        .config()
        .compiled_outputs
        .set(["target".to_owned(), "target/clippy".to_owned()].into());
    fixture.record_pack();
    let home = path.with_file_name("worker-home");
    let room = Arc::new(MeasuredScratch {
        outside: home.join("targets/bench"),
        clippy: path.join("target/clippy"),
    });
    let tests = path.join("target/debug/kept-test");
    for file in [
        &room.outside.join("bench-bin"),
        &room.clippy.join("lint.rmeta"),
        &tests,
    ] {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "warm").unwrap();
    }

    // An unrelated check is still reading the tree. Its shared lock excludes tree cleanup
    // even though it has no reason to keep the separate count target.
    let reader = crate::trees::command_lock(path).unwrap();
    reader.lock_shared().unwrap();
    let run = || run_gate(&world, &tree, trees, path, room.clone());
    let before = run();
    assert_eq!(outcome(&before.run, LINT), Outcome::Incomplete);
    assert_eq!(outcome(&before.run, TEST), Outcome::Incomplete);
    let refusals: BTreeMap<_, _> = world
        .hub
        .stored_records()
        .into_iter()
        .filter_map(|record| {
            let DiskObservation::Refused { admission, .. } = record.disk? else {
                return None;
            };
            assert_eq!(admission.free_bytes, INITIAL_FREE);
            Some((admission.product, admission.predicted_growth_bytes))
        })
        .collect();
    assert_eq!(
        refusals,
        [
            ("clippy".to_owned(), 4_791_219_200),
            ("rust-tests".to_owned(), 4_140_067_840),
        ]
        .into()
    );
    assert!(world.launcher.commands("make").is_empty());

    trees
        .config()
        .outside_reclaim
        .set(Some(crate::trees::OutsideReclaim {
            home: home.clone(),
            caches: [(
                "bench".to_owned(),
                OutsideCache {
                    family: "counts".to_owned(),
                    home: "targets/bench".to_owned(),
                    lock: "bench.lock".to_owned(),
                },
            )]
            .into(),
        }));
    let active = trees.hold_outside_cache(&tree, "counts").unwrap().unwrap();
    assert_eq!(outcome(&run().run, TEST), Outcome::Incomplete);
    drop(active);
    let tool = File::create(home.join("bench.lock")).unwrap();
    tool.lock().unwrap();
    assert_eq!(outcome(&run().run, LINT), Outcome::Incomplete);
    drop(tool);
    assert!(room.outside.is_dir());

    let after = run();
    assert_eq!(before.scoped, after.scoped);
    assert_eq!(outcome(&after.run, LINT), Outcome::Pass);
    assert_eq!(outcome(&after.run, TEST), Outcome::Pass);
    assert_eq!(world.launcher.commands("make").len(), 2);
    assert_eq!(room.available(path).unwrap() - CLIPPY_GROWTH, 120_636_894);
    assert_eq!(room.available(path).unwrap() - TEST_GROWTH, 641_557_982);
    assert!(trees.has_deferred_outside(&tree, "counts"));
    assert!(room.clippy.is_dir());
    assert!(tests.is_file());
    drop(reader);
}
