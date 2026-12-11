//! Tests that cloud preflight probes a calibrated family only when the ticket's gate would need
//! its measurement, driven against `ignite_core::fakes`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignite_core::config::Config;
use ignite_core::fakes::FakeLauncher;
use ignite_core::ids::{Commit, SessionId, TicketId, TreeId};
use ignite_core::manifest::Manifest;
use ignite_core::protocol::Usage;
use ignite_core::traits::RunResult;

use crate::claim::HeldInfo;
use crate::claim::fakes::{World, ticket};
use crate::cloud_preflight::{PackBackend, run};
use crate::manifests::LiveManifest;
use crate::trees::{PackOutcome, PackProbe};

/// The config has no `[hub.mirror]`, so preflight never asks for a pack.
struct NoPacks;

impl PackBackend for NoPacks {
    fn probe(
        &self,
        _: &TreeId,
        _: &str,
        _: &[String],
        _: Option<&Commit>,
    ) -> Result<PackProbe, String> {
        unreachable!("no mirror is configured")
    }

    fn unpack(
        &self,
        _: &TreeId,
        _: &str,
        _: &[String],
        _: Option<&Commit>,
    ) -> Result<PackOutcome, String> {
        unreachable!("no mirror is configured")
    }
}

const CONFIG: &str = r#"[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = ".trees"
checks = "checks"

[hub]
url = "http://127.0.0.1:1"
project = "demo"

[gate]
threshold = 0.004
seconds = 60

[pool.cloud]
launcher = "m1"
environment = "env_1"
repository = "https://example.invalid/repo"
launch_tier = "light"
"#;

/// A count family like the repository's, whose own files are the benchmarks and the tools that
/// measure them, and whose listing first installs the measuring tools.
const FAMILIES: &str = r#"[family.meter]
kind = "regression"
adapter = "jsonl"
machine_relative = true
stage = "after-master"
platforms = ["macos", "linux"]
dispatch_paths = ["core/bench/**", "tools/meter.py"]
list = "list-meter"
run = "run-meter {checks}"
inputs = ["core/**", "tools/meter.py"]
"#;

/// A world whose leased tree at the returned path declares [`FAMILIES`], with the `meter`
/// listing scripted to run into its hang limit, as the cold Gungraun install did.
fn hanging_meter() -> (World, Arc<FakeLauncher>, PathBuf) {
    let mut world = World::new();
    let launcher = Arc::new(FakeLauncher::default());
    world.ctx.launcher = launcher.clone();
    world.ctx.config = Config::parse("ignite.toml", CONFIG).unwrap();
    world.ctx.machine = ignite_core::ids::MachineId::new("cloud-cse_1").unwrap();
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-preflight-scope-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join("checks")).unwrap();
    fs::write(dir.join("checks/families.toml"), FAMILIES).unwrap();
    let output = dir.join("meter.out");
    fs::write(&output, "").unwrap();
    launcher.script(
        &["list-meter"],
        RunResult {
            exit: None,
            output,
            usage: Usage::default(),
            hung: true,
        },
    );
    (world, launcher, dir)
}

fn held(dir: &Path, body: &str) -> HeldInfo {
    HeldInfo {
        ticket: TicketId::new("T.1").unwrap(),
        session: SessionId::new("cse_1").unwrap(),
        tree: TreeId::new("tree-01").unwrap(),
        path: dir.to_path_buf(),
        detail: Some(ticket("T.1", "Work", body)),
    }
}

fn manifest() -> LiveManifest {
    LiveManifest::new(
        Manifest::from_files(&[(PathBuf::from("checks/f.toml"), FAMILIES.to_owned())]).unwrap(),
    )
}

/// A ticket about the client named none of the count family's files, yet its session was
/// released because the count listing hung while it installed the measuring tools.
#[test]
fn a_family_whose_files_the_ticket_does_not_name_is_not_probed() {
    let (world, launcher, dir) = hanging_meter();
    let held = held(&dir, "Edit `app/screen.rs` and `core/lib.rs`.");

    let verdict = run(&world.ctx, &held, &manifest(), &NoPacks);

    assert!(verdict.passed(), "{}", verdict.render());
    assert!(
        verdict
            .runtime
            .summary
            .contains("meter not probed (ticket names none of its files)"),
        "{}",
        verdict.render()
    );
    assert!(launcher.runs().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_ticket_naming_the_familys_files_still_fails_on_a_hung_probe() {
    let (world, launcher, dir) = hanging_meter();
    let held = held(&dir, "Fix `tools/meter.py`.");

    let verdict = run(&world.ctx, &held, &manifest(), &NoPacks);

    assert!(!verdict.passed(), "{}", verdict.render());
    assert_eq!(verdict.runtime.problems, ["meter: runtime probe hung"]);
    assert_eq!(launcher.runs().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_ticket_that_requires_the_family_still_probes_it() {
    let (world, launcher, dir) = hanging_meter();
    let mut held = held(&dir, "Edit `app/screen.rs`.");
    if let Some(detail) = held.detail.as_mut() {
        detail.labels.push("check:meter".to_owned());
    }

    let verdict = run(&world.ctx, &held, &manifest(), &NoPacks);

    assert!(!verdict.passed(), "{}", verdict.render());
    assert_eq!(launcher.runs().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}
