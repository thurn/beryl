//! Tests for cloud preflight during `ignite start`, driven against `ignite_core::fakes`.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ignite_core::config::Config;
use ignite_core::fakes::{FakeBuilds, FakeLauncher};
use ignite_core::ids::{Commit, TreeId};
use ignite_core::manifest::Manifest;
use ignite_core::protocol::Usage;
use ignite_core::protocol::client::Exit;
use ignite_core::traits::{BuildResult, RunResult};

use super::*;
use crate::claim::fakes::{World, ticket};
use crate::trees::{PackOutcome, PackProbe};

struct FakePacks {
    probe: Mutex<Result<PackProbe, String>>,
    unpack: Mutex<Result<PackOutcome, String>>,
    probe_calls: Mutex<usize>,
    unpack_calls: Mutex<usize>,
    last_fallback: Mutex<Option<Commit>>,
}

impl FakePacks {
    fn fitting() -> Arc<Self> {
        let commit = Commit::new("aaaaaaa111111111111111111111111111111111").unwrap();
        Arc::new(Self {
            probe: Mutex::new(Ok(PackProbe::Fits {
                commit: commit.clone(),
                behind: 1,
                shortfall: None,
            })),
            unpack: Mutex::new(Ok(PackOutcome::Unpacked {
                commit,
                behind: 1,
                bytes: 1_000_000,
                dirs: vec!["core/target".to_owned()],
                touched: 0,
                outside: Vec::new(),
                shortfall: None,
            })),
            probe_calls: Mutex::new(0),
            unpack_calls: Mutex::new(0),
            last_fallback: Mutex::new(None),
        })
    }

    fn set_probe(&self, result: Result<PackProbe, String>) {
        *self.probe.lock().unwrap() = result;
    }

    fn set_unpack(&self, result: Result<PackOutcome, String>) {
        *self.unpack.lock().unwrap() = result;
    }

    fn probe_calls(&self) -> usize {
        *self.probe_calls.lock().unwrap()
    }

    fn unpack_calls(&self) -> usize {
        *self.unpack_calls.lock().unwrap()
    }

    fn last_fallback(&self) -> Option<Commit> {
        self.last_fallback.lock().unwrap().clone()
    }
}

impl PackBackend for FakePacks {
    fn probe(
        &self,
        _tree: &TreeId,
        _url: &str,
        _required: &[String],
        fallback: Option<&Commit>,
    ) -> Result<PackProbe, String> {
        *self.probe_calls.lock().unwrap() += 1;
        *self.last_fallback.lock().unwrap() = fallback.cloned();
        match &*self.probe.lock().unwrap() {
            Ok(PackProbe::UpToDate { built, pack }) => Ok(PackProbe::UpToDate {
                built: built.clone(),
                pack: pack.clone(),
            }),
            Ok(PackProbe::Fits {
                commit,
                behind,
                shortfall,
            }) => Ok(PackProbe::Fits {
                commit: commit.clone(),
                behind: *behind,
                shortfall: shortfall.clone(),
            }),
            Ok(PackProbe::Unusable(reason)) => Ok(PackProbe::Unusable(reason.clone())),
            Err(err) => Err(err.clone()),
        }
    }

    fn unpack(
        &self,
        _tree: &TreeId,
        _url: &str,
        _required: &[String],
        fallback: Option<&Commit>,
    ) -> Result<PackOutcome, String> {
        *self.unpack_calls.lock().unwrap() += 1;
        *self.last_fallback.lock().unwrap() = fallback.cloned();
        match &*self.unpack.lock().unwrap() {
            Ok(PackOutcome::Unpacked {
                commit,
                behind,
                bytes,
                dirs,
                touched,
                outside,
                shortfall,
            }) => Ok(PackOutcome::Unpacked {
                commit: commit.clone(),
                behind: *behind,
                bytes: *bytes,
                dirs: dirs.clone(),
                touched: *touched,
                outside: outside.clone(),
                shortfall: shortfall.clone(),
            }),
            Ok(PackOutcome::Skipped(reason)) => Ok(PackOutcome::Skipped(reason.clone())),
            Err(err) => Err(err.clone()),
        }
    }
}

fn cloud_config_toml(skips: &str, refuse_paths: &str, with_mirror: bool) -> String {
    let mirror = if with_mirror {
        "[hub.mirror]\nurl = \"https://mirror.invalid\"\ncommand = [\"true\"]\n"
    } else {
        ""
    };
    format!(
        r#"[repository]
remote = "origin"
staging = "staging"
master = "master"
green = "refs/ignite/green"
trees = ".trees"
checks = "checks"

[hub]
url = "http://127.0.0.1:1"
project = "demo"
{mirror}
[gate]
threshold = 0.004
seconds = 60

[pool.cloud]
launcher = "m1"
environment = "env_1"
repository = "https://example.invalid/repo"
launch_tier = "light"
skips = {{ {skips} }}
refuse_paths = [{refuse_paths}]
repack_paths = ["core/**"]
"#
    )
}

fn test_manifest() -> Manifest {
    Manifest::from_files(&[(
        PathBuf::from("checks/families.toml"),
        r#"[family.unit]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list-unit"
run = "run-unit {checks}"
inputs = ["core/**"]

[product.py-env]
build = "sync-env"
inputs = ["tools/pyproject.toml"]
outputs = ["tools/.venv"]

[product.meter-bin]
build = "build-meter"
compiles = true
inputs = ["core/**"]
outputs = ["core/target"]

[family.meter]
kind = "regression"
adapter = "jsonl"
machine_relative = true
platforms = ["macos", "linux"]
needs = ["py-env", "meter-bin"]
list_needs = []
list = "list-meter"
run = "run-meter {checks}"
inputs = ["core/**"]

[family.desktop]
kind = "regression"
adapter = "jsonl"
machine_relative = true
platforms = ["macos", "linux"]
list = "list-desktop"
run = "run-desktop {checks}"
inputs = ["app/**"]
"#
        .to_owned(),
    )])
    .unwrap()
}

fn script_output(dir: &Path, name: &str, body: &str, exit: i32) -> RunResult {
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    RunResult {
        exit: Some(exit),
        output: path,
        usage: Usage::default(),
        hung: false,
    }
}

fn cloud_world(
    checkout_toml: &str,
    staging_toml: Option<&str>,
    green_toml: Option<&str>,
) -> (World, Arc<FakeLauncher>, PathBuf) {
    let mut world = World::new();
    let launcher = Arc::new(FakeLauncher::default());
    world.ctx.launcher = launcher.clone();
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-cloud-preflight-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    world.ctx.config = Config::parse("ignite.toml", checkout_toml).unwrap();
    world.ctx.machine = ignite_core::ids::MachineId::new("cloud-cse_1").unwrap();
    let staging = Commit::new("bbbbbbb222222222222222222222222222222222").unwrap();
    let green = Commit::new("ccccccc333333333333333333333333333333333").unwrap();
    world.git.set_tip("staging", staging.clone());
    world.git.set_tip("refs/ignite/green", green.clone());
    if let Some(toml) = staging_toml {
        world.git.set_file(&staging, "ignite.toml", toml);
    }
    if let Some(toml) = green_toml {
        world.git.set_file(&green, "ignite.toml", toml);
    }
    (world, launcher, dir)
}

fn run_start(world: &World, packs: Arc<FakePacks>, ticket_id: &str) -> Reply {
    let verb = CloudStartVerb {
        inner: StartVerb(world.claims.clone()),
        claims: world.claims.clone(),
        manifest: LiveManifest::new(test_manifest()),
        packs,
    };
    let req = world.request("start", &[ticket_id], "/repo", "cse_1");
    verb.run(&world.ctx, &req)
}

#[test]
fn passing_preflight_prints_verdict_and_unpacks_pack() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, r#""app/**""#, true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    world
        .desk
        .add(ticket("T.1", "Update docs", "Edit `docs/readme.md`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );
    let packs = FakePacks::fitting();

    let reply = run_start(&world, packs.clone(), "T.1");
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("preflight pass"), "{}", reply.text);
    assert!(
        reply.text.contains("pack     aaaaaaa fits"),
        "{}",
        reply.text
    );
    assert!(
        reply
            .text
            .contains("gate     staging: meter, unit (1 skipped)"),
        "{}",
        reply.text
    );
    assert!(
        reply
            .text
            .contains("runtime  meter calibrated (d3700cb3ecde)"),
        "{}",
        reply.text
    );
    assert_eq!(packs.unpack_calls(), 1);
    assert_eq!(packs.probe_calls(), 0);
    assert!(world.desk.releases.lock().unwrap().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pack_fit_failure_releases_ticket_with_reason() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    world
        .desk
        .add(ticket("T.2", "Engine work", "Edit `core/lib.rs`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );
    let packs = FakePacks::fitting();
    packs.set_unpack(Ok(PackOutcome::Skipped(
        "even without app/target, the pack needs 22.0 GB, and the disk has 18.0 GB free".to_owned(),
    )));

    let reply = run_start(&world, packs.clone(), "T.2");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(reply.text.contains("preflight fail"), "{}", reply.text);
    assert!(reply.text.contains("needs 22.0 GB"), "{}", reply.text);
    assert!(reply.text.contains("released T.2:"), "{}", reply.text);

    let releases = world.desk.releases.lock().unwrap();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].ticket.as_str(), "T.2");
    assert!(
        releases[0].note.contains("needs 22.0 GB"),
        "{}",
        releases[0].note
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mismatched_count_runtime_fails_preflight_without_unpacking_and_releases() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    world
        .desk
        .add(ticket("T.3", "Check runtime", "Edit `docs/a.md`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            "counts setup: incompatible calibration for verifier cloud: guest\n\
             {\"check\":\"meter:rollouts\",\"inputs\":[]}\n",
            0,
        ),
    );
    let packs = FakePacks::fitting();

    let reply = run_start(&world, packs.clone(), "T.3");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(reply.text.contains("preflight fail"), "{}", reply.text);
    assert!(
        reply
            .text
            .contains("meter: no calibration digest (counts setup: incompatible calibration for verifier cloud: guest)"),
        "{}",
        reply.text
    );
    assert!(reply.text.contains("released T.3:"), "{}", reply.text);
    // Pack was probed for the verdict but never extracted.
    assert_eq!(packs.probe_calls(), 1);
    assert_eq!(packs.unpack_calls(), 0);

    let releases = world.desk.releases.lock().unwrap();
    assert_eq!(releases.len(), 1);
    assert!(
        releases[0].note.contains("no calibration digest"),
        "{}",
        releases[0].note
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn staging_skips_take_precedence_over_lagging_green_and_checkout() {
    let old_toml = cloud_config_toml("", "", true);
    let staging_toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (world, launcher, dir) = cloud_world(&old_toml, Some(&staging_toml), Some(&old_toml));
    world
        .desk
        .add(ticket("T.4", "Resumed work", "Edit `docs/a.md`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );
    // If `desktop` were listed, it would fail with no digest.
    launcher.script(&["list-desktop"], script_output(&dir, "desktop.out", "", 1));
    let packs = FakePacks::fitting();

    let reply = run_start(&world, packs, "T.4");
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(
        reply
            .text
            .contains("gate     staging: meter, unit (1 skipped)"),
        "{}",
        reply.text
    );
    assert!(
        !launcher
            .runs()
            .iter()
            .any(|spec| spec.args.first().map(String::as_str) == Some("list-desktop"))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn required_skipped_family_fails_preflight_and_releases() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    let mut t = ticket("T.5", "Fix desktop check", "Repair the desktop family.");
    t.labels.push("check:desktop".to_owned());
    world.desk.add(t);
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );
    let packs = FakePacks::fitting();

    let reply = run_start(&world, packs.clone(), "T.5");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(
        reply
            .text
            .contains("desktop is skipped on cloud (needs fleet) but required"),
        "{}",
        reply.text
    );
    assert_eq!(packs.probe_calls(), 1);
    assert_eq!(packs.unpack_calls(), 0);
    let releases = world.desk.releases.lock().unwrap();
    assert_eq!(releases.len(), 1);
    assert!(
        releases[0].note.contains("desktop is skipped on cloud"),
        "{}",
        releases[0].note
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refused_path_fails_preflight_and_releases() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, r#""app/**""#, true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    world
        .desk
        .add(ticket("T.6", "Edit app", "Change `app/src/main.rs`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );
    let packs = FakePacks::fitting();

    let reply = run_start(&world, packs.clone(), "T.6");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(
        reply
            .text
            .contains("names app/src/main.rs, matching [pool.cloud] refuse_paths"),
        "{}",
        reply.text
    );
    assert_eq!(packs.unpack_calls(), 0);
    assert_eq!(world.desk.releases.lock().unwrap().len(), 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn combined_failures_are_reported_in_one_verdict() {
    let toml = cloud_config_toml("", "", true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    world.desk.add(ticket("T.7", "Docs", "Edit `docs/a.md`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            "{\"check\":\"meter:rollouts\",\"inputs\":[]}\n",
            0,
        ),
    );
    launcher.script(
        &["list-desktop"],
        script_output(
            &dir,
            "desktop.out",
            "{\"check\":\"desktop:frame\",\"inputs\":[]}\n",
            0,
        ),
    );
    let packs = FakePacks::fitting();
    packs.set_probe(Ok(PackProbe::Unusable(
        "the mirror has no pack of bbbbbbb".to_owned(),
    )));

    let reply = run_start(&world, packs.clone(), "T.7");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(reply.text.contains("preflight fail"), "{}", reply.text);
    assert!(
        reply.text.contains("the mirror has no pack of bbbbbbb"),
        "{}",
        reply.text
    );
    assert!(
        reply.text.contains("desktop: no calibration digest"),
        "{}",
        reply.text
    );
    assert!(
        reply.text.contains("meter: no calibration digest"),
        "{}",
        reply.text
    );
    let releases = world.desk.releases.lock().unwrap();
    assert_eq!(releases.len(), 1);
    assert!(releases[0].note.contains("no pack"));
    assert!(releases[0].note.contains("desktop: no calibration digest"));
    assert!(releases[0].note.contains("meter: no calibration digest"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn preflight_passes_green_commit_as_pack_fallback() {
    let config = cloud_config_toml(r#"desktop = "no GPU""#, "", true);
    let (world, launcher, dir) = cloud_world(&config, Some(&config), None);
    world.desk.add(ticket("T.8", "Resume", "Edit `docs/a.md`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );
    let packs = FakePacks::fitting();

    let reply = run_start(&world, packs.clone(), "T.8");
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert_eq!(
        packs.last_fallback(),
        Some(Commit::new("ccccccc333333333333333333333333333333333").unwrap())
    );

    let _ = fs::remove_dir_all(&dir);
}

/// A container's snapshot holds a Python environment built from the inputs of the day it was
/// taken. When those inputs have changed, the calibrated family's listing fails with the stale
/// environment unless preflight makes the product current first, even though the family's
/// `list_needs` is empty. The compiling product waits for the build pack.
#[test]
fn listing_builds_the_non_compiling_products_its_family_needs_first() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (mut world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    let builds = Arc::new(FakeBuilds::default());
    world.ctx.builds = builds.clone();
    world
        .desk
        .add(ticket("T.8", "Docs", "Edit `docs/readme.md`."));
    launcher.script(
        &["list-meter"],
        script_output(
            &dir,
            "meter.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"d3700cb3ecde9999"}"#,
            0,
        ),
    );

    let reply = run_start(&world, FakePacks::fitting(), "T.8");
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    let built: Vec<String> = builds.requests().into_iter().map(|(_, p, _)| p).collect();
    assert_eq!(built, ["py-env"]);

    let _ = fs::remove_dir_all(&dir);
}

/// A product the listing needs that fails to build is the container's failure: the listing
/// does not run, and the release is not counted toward holding the ticket back.
#[test]
fn a_listing_product_that_fails_to_build_releases_as_the_containers_failure() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (mut world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    let builds = Arc::new(FakeBuilds::default());
    world.ctx.builds = builds.clone();
    world
        .desk
        .add(ticket("T.9", "Docs", "Edit `docs/readme.md`."));
    let output = dir.join("py-env.out");
    fs::write(&output, "Resolved 40 packages\nerror: no network\n").unwrap();
    // The fake world leases its first free tree to the claim.
    let tree = TreeId::new("tree-01").unwrap();
    builds.script(
        &tree,
        "py-env",
        BuildResult::Failed {
            output,
            usage: Usage::default(),
        },
    );

    let reply = run_start(&world, FakePacks::fitting(), "T.9");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    assert!(
        reply
            .text
            .contains("meter: py-env failed to build (error: no network)"),
        "{}",
        reply.text
    );
    assert!(
        launcher
            .runs()
            .iter()
            .all(|run| run.args[0] != "list-meter"),
        "the listing ran after its product failed"
    );
    let releases = world.desk.releases.lock().unwrap();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].cause, ReleaseCause::CloudEnvironment);
    assert!(!releases[0].cause.counts());

    let _ = fs::remove_dir_all(&dir);
}

/// A gate failure says the ticket cannot run in a cloud container, so it still counts.
#[test]
fn a_gate_failure_releases_as_giving_up() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, r#""app/**""#, true);
    let (world, _launcher, dir) = cloud_world(&toml, Some(&toml), None);
    world
        .desk
        .add(ticket("T.10", "App work", "Edit `app/main.rs`."));

    let reply = run_start(&world, FakePacks::fitting(), "T.10");
    assert_eq!(reply.exit, Exit::CheckFailed, "{}", reply.text);
    let releases = world.desk.releases.lock().unwrap();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].cause, ReleaseCause::GaveUp);

    let _ = fs::remove_dir_all(&dir);
}

/// A ticket's saved branch can predate `staging`. When the project's Python package was
/// renamed, `staging`'s listing imported the new name and a saved branch's tree held only the
/// old one, so the probe failed. The probe now runs the tree's own declaration of the family.
#[test]
fn runtime_probe_runs_the_leased_trees_own_listing() {
    let toml = cloud_config_toml(r#"desktop = "needs fleet""#, "", true);
    let (world, launcher, dir) = cloud_world(&toml, Some(&toml), None);
    fs::create_dir_all(dir.join("checks")).unwrap();
    fs::write(
        dir.join("checks/families.toml"),
        r#"[family.meter]
kind = "regression"
adapter = "jsonl"
machine_relative = true
platforms = ["macos", "linux"]
list = "list-meter-old"
run = "run-meter-old {checks}"
inputs = ["core/**"]
"#,
    )
    .unwrap();
    launcher.script(
        &["list-meter"],
        script_output(&dir, "new.out", "No module named 'renamed_tools'\n", 1),
    );
    launcher.script(
        &["list-meter-old"],
        script_output(
            &dir,
            "old.out",
            r#"{"check":"meter:rollouts","inputs":[],"digest":"0123456789abcdef"}"#,
            0,
        ),
    );
    let held = HeldInfo {
        ticket: ignite_core::ids::TicketId::new("T.11").unwrap(),
        session: ignite_core::ids::SessionId::new("cse_1").unwrap(),
        tree: TreeId::new("tree-01").unwrap(),
        path: dir.clone(),
        detail: None,
    };

    let verdict = run(
        &world.ctx,
        &held,
        &LiveManifest::new(test_manifest()),
        FakePacks::fitting().as_ref(),
    );
    assert!(verdict.passed(), "{}", verdict.render());
    assert!(
        verdict
            .runtime
            .summary
            .contains("meter calibrated (0123456789ab)"),
        "{}",
        verdict.render()
    );
    let listed: Vec<String> = launcher.runs().iter().map(|r| r.args[0].clone()).collect();
    assert_eq!(listed, ["list-meter-old"]);

    let _ = fs::remove_dir_all(&dir);
}
