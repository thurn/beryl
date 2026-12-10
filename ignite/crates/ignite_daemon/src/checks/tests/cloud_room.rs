//! The mixed gate after a rebase can need a new test build beside a warm lint target.

use ignite_core::protocol::hub::RunStage;
use std::fs::File;
use std::time::Duration;

use ignite_core::protocol::hub::DiskObservation;

use super::*;
use crate::build::{BuildManager, BuildSettings, DiskRoom, TreeFacts};
use crate::steps::{Kind, Steps, Work};

const GB: u64 = ignite_core::capacity::BYTES_PER_GB;
const FREE: u64 = 1_800_000_000;
const MEASURED: u64 = 4_700_000_000;

const MIXED_GATE: &str = r#"
[product.rust-tests]
build = "make tests"
compiles = true
inputs = ["src"]
outputs = ["target"]

[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
always = true
list_needs = []
needs = ["rust-tests"]
list = "lister"
run = "runner {checks}"
inputs = ["src"]

[family.lint]
kind = "regression"
adapter = "jsonl"
platforms = "any"
always = true
builds = true
list = "lister"
run = "runner {checks}"
inputs = ["src"]

"#;

impl TreeFacts for FakeTrees {
    fn path(&self, tree: &TreeId) -> Option<PathBuf> {
        TreeSource::path(self, tree)
    }

    fn tracked(&self, path: &Path) -> Result<Vec<String>> {
        TreeSource::tracked(self, path)
    }

    fn crate_graph(&self, path: &Path, tracked: &[String]) -> Result<CrateGraph> {
        TreeSource::crate_graph(self, path, tracked)
    }
}

struct ScratchRoom {
    lint_cache: PathBuf,
    remaining: u64,
    reader: Mutex<Option<File>>,
    finish_reader_on_wait: bool,
}

impl DiskRoom for ScratchRoom {
    fn available(&self, _: &Path) -> Option<u64> {
        Some(if self.lint_cache.exists() {
            FREE
        } else {
            self.remaining
        })
    }

    fn pause(&self, _: Duration) {
        if self.finish_reader_on_wait
            && let Some(reader) = self.reader.lock().unwrap().take()
        {
            assert!(self.lint_cache.is_file());
            drop(reader);
        }
    }
}

struct RebasingGate {
    world: World,
    build_tree: crate::trees::tests::Fixture,
    tree: TreeId,
    room: Arc<ScratchRoom>,
}

impl RebasingGate {
    fn new(remaining: u64, held: bool, finish_reader_on_wait: bool) -> Self {
        let world = world(MIXED_GATE, &["src/a.py"], FakeHistory::default());
        *world.launcher.listing.lock().unwrap() =
            "{\"check\":\"lint:all\"}\n{\"check\":\"rust:tests\"}\n".to_owned();
        let build_tree = crate::trees::tests::Fixture::checkout_only(1);
        let tree = build_tree.lease("T.1", false).tree;
        build_tree
            .trees
            .config()
            .compiled_outputs
            .set(["target".to_owned(), "target/clippy".to_owned()].into());
        let lint_cache = build_tree.repo.join("target/clippy/debug/warm.rmeta");
        fs::create_dir_all(lint_cache.parent().unwrap()).unwrap();
        fs::write(&lint_cache, [1; 3072]).unwrap();
        let built = build_tree.repo.join("target/debug/kept-test");
        fs::create_dir_all(built.parent().unwrap()).unwrap();
        fs::write(built, "seeded tests").unwrap();
        let reader = held.then(|| {
            let lock = crate::trees::command_lock(&build_tree.repo).unwrap();
            lock.lock_shared().unwrap();
            lock
        });
        let room = Arc::new(ScratchRoom {
            lint_cache,
            remaining,
            reader: Mutex::new(reader),
            finish_reader_on_wait,
        });
        Self {
            world,
            build_tree,
            tree,
            room,
        }
    }

    fn run(&self) -> GateRun {
        let world = &self.world;
        let path = &self.build_tree.repo;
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
        .with_room(self.room.clone())
        .with_room_outputs(BTreeMap::from([(
            "rust-tests".to_owned(),
            vec!["target".to_owned(), "target/clippy".to_owned()],
        )]));
        builds.attach_trees(&self.build_tree.trees);
        builds.seed_growth("rust-tests", &[MEASURED, MEASURED]);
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
        steps.measure_disk(|| Some(FREE));
        let activity = steps.begin(Kind::Verb("land".to_owned()), Work::default());
        let _entered = activity.enter();
        let gate = checks.gate_carrying(
            &ctx,
            &self.tree,
            &RunOptions {
                verb: "land".to_owned(),
                class: Class::Land,
                stage: RunStage::Gate,
                ..options(false)
            },
            Some(&super::super::Carried {
                families: vec!["lint".to_owned(), "rust".to_owned()],
                moved: vec!["src/a.py".to_owned()],
            }),
            &super::super::Excused::new(),
        );
        assert_eq!(gate.scoped, ["lint", "rust"]);
        assert_eq!(outcome(&gate.run, "lint:all"), Outcome::Pass);
        assert_eq!(
            fs::read_to_string(path.join("target/debug/kept-test")).unwrap(),
            "seeded tests",
        );
        checks
            .cache
            .record_waits_and_disk(&activity.disk_test_snapshot(), "version");
        gate
    }

    fn refusal(&self) -> DiskObservation {
        self.world
            .hub
            .stored_records()
            .into_iter()
            .find_map(|record| {
                (record.verb == "disk-refusal" && record.family.as_deref() == Some("land"))
                    .then_some(record.disk)
                    .flatten()
            })
            .expect("the gate recorded its final admission")
    }
}

#[test]
fn a_rebased_mixed_gate_reclaims_the_lint_target_when_its_reader_finishes() {
    let f = RebasingGate::new(4_800_000_000, true, true);
    let gate = f.run();
    assert!(gate.run.passed(), "{gate:?}");
    assert_eq!(outcome(&gate.run, "rust:tests"), Outcome::Pass);
    assert!(!f.room.lint_cache.exists());
    assert_eq!(f.world.launcher.commands("make").len(), 1);
}

#[test]
fn a_rebased_mixed_gate_records_the_guard_when_it_cannot_reclaim() {
    let f = RebasingGate::new(4_800_000_000, true, false);
    let gate = f.run();
    assert_eq!(outcome(&gate.run, "rust:tests"), Outcome::Incomplete);
    assert!(f.room.lint_cache.is_file());
    assert!(f.world.launcher.commands("make").is_empty());
    let DiskObservation::Refused {
        admission,
        reclaimable_bytes,
        reclaimed_bytes,
        reason,
    } = f.refusal()
    else {
        panic!("expected a disk refusal");
    };
    assert_eq!(admission.product, "rust-tests");
    assert_eq!(admission.free_bytes, FREE);
    assert_eq!(admission.predicted_growth_bytes, MEASURED + MEASURED / 4);
    assert_eq!(admission.measured_growth_bytes, Some(MEASURED));
    assert_eq!(reclaimable_bytes, Some(3072));
    assert_eq!(reclaimed_bytes, 0);
    assert!(reason.contains("shared tree command lock"), "{reason}");
}

#[test]
fn a_rebased_mixed_gate_records_the_final_space_when_the_cache_is_too_small() {
    let f = RebasingGate::new(3 * GB, false, false);
    let gate = f.run();
    assert_eq!(outcome(&gate.run, "rust:tests"), Outcome::Incomplete);
    assert!(f.world.launcher.commands("make").is_empty());
    let DiskObservation::Refused {
        admission,
        reclaimable_bytes,
        reclaimed_bytes,
        reason,
    } = f.refusal()
    else {
        panic!("expected a disk refusal");
    };
    assert_eq!(admission.free_bytes, 3 * GB);
    assert_eq!(reclaimable_bytes, Some(0));
    assert_eq!(reclaimed_bytes, 3072);
    assert!(
        reason.contains("no eligible configured outputs remain"),
        "{reason}"
    );
    let output = fs::read_to_string(&gate.run.build_failures[0].1).unwrap();
    assert!(output.contains("3000000000 free bytes"), "{output}");
    assert!(
        super::super::verbs::gate_lines(&gate)
            .iter()
            .any(|(_, line)| {
                line.contains("3000000000 free bytes") && line.contains("0 reclaimable bytes")
            })
    );
}

#[cfg(unix)]
#[path = "cloud_outside_room.rs"]
mod outside;
