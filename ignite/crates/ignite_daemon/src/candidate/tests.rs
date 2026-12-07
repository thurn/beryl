//! Candidate runs against a scripted listing, the fake hub and the fake launcher.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ignite_core::config::{Config, Os};
use ignite_core::fakes::{FakeBuilds, FakeClock, FakeGit, FakeHub, FakeLauncher};
use ignite_core::ids::{CheckName, Commit, InputHash, MachineId, RecordId, TicketId};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::{
    CandidateOutcome, NewResult, OpenRegression, ResultCost, ResultKey,
};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Hub, Result};

use super::{Sent, run};
use crate::server::Context;
use crate::tip::{
    ListingPhase, TipCheck, TipCheckKind, TipLanding, TipRun, TipSet, TipWork, Unlisted,
};

const CONFIG: &str = r#"
[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = "trees"
checks = "checks"
[hub]
url = "http://localhost:1"
project = "test"
[gate]
threshold = 0.004
seconds = 60
[machine.mac]
os = "macos"
ticket_trees = 1
landing_trees = 2
[machine.windows]
os = "windows"
ticket_trees = 1
landing_trees = 2
"#;

fn commit(text: &str) -> Commit {
    Commit::new(text).unwrap()
}

fn name(text: &str) -> CheckName {
    CheckName::new(text).unwrap()
}

/// A check named `<family>:<test>`, keyed for `platform`, whose input hash is `hash` repeated.
fn check(family: &str, test: &str, hash: char, platform: Option<Os>) -> TipCheck {
    let check = name(&format!("{family}:{test}"));
    TipCheck {
        key: ResultKey {
            check: check.clone(),
            hash: InputHash::new(hash.to_string().repeat(64)).unwrap(),
            platform,
        },
        check,
        family: family.to_owned(),
        inputs: Vec::new().into(),
        runnable: true,
        reuse: true,
        machine_relative: false,
        kind: TipCheckKind::Other,
    }
}

/// A listing scripted for every commit, and the outcome each run gives a check (a pass unless
/// set). A run stores its results at the hub under the checks' keys, as the real runner does.
#[derive(Default)]
struct Work {
    listing: Mutex<TipSet>,
    outcomes: Mutex<HashMap<CheckName, Outcome>>,
    exploration: BTreeSet<String>,
    /// The checks each run was asked to run.
    runs: Mutex<Vec<Vec<CheckName>>>,
}

impl Work {
    fn ran(&self) -> Vec<CheckName> {
        self.runs
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .cloned()
            .collect()
    }
}

impl TipWork for Work {
    fn checks(&self, _ctx: &Context, _commit: &Commit, phase: ListingPhase) -> Result<TipSet> {
        assert_eq!(phase, ListingPhase::All);
        Ok(self.listing.lock().unwrap().clone())
    }

    fn run(
        &self,
        ctx: &Context,
        _commit: &Commit,
        checks: &[CheckName],
        _rerun: bool,
        pre_move: bool,
    ) -> Vec<TipRun> {
        // A candidate never draws on the tip reserve.
        assert!(!pre_move);
        self.runs.lock().unwrap().push(checks.to_vec());
        let listing = self.listing.lock().unwrap();
        checks
            .iter()
            .map(|check| {
                let outcome = self
                    .outcomes
                    .lock()
                    .unwrap()
                    .get(check)
                    .copied()
                    .unwrap_or(Outcome::Pass);
                let listed = listing
                    .checks
                    .iter()
                    .find(|c| c.runnable && c.check == *check)
                    .unwrap();
                let output = (outcome == Outcome::Fail).then(|| format!("{check} failed"));
                ctx.hub
                    .store(&[NewResult {
                        key: listed.key.clone(),
                        outcome,
                        machine: ctx.machine.clone(),
                        record: RecordId(1),
                        output: output.clone(),
                        cost: ResultCost::default(),
                        areas: Vec::new(),
                    }])
                    .unwrap();
                TipRun {
                    check: check.clone(),
                    input_hash: None,
                    failure_key: (outcome == Outcome::Fail).then(|| listed.key.clone()),
                    outcome,
                    output,
                    reason: None,
                    build: None,
                }
            })
            .collect()
    }

    fn landings(&self, _ctx: &Context, _from: &Commit, _to: &Commit) -> Result<Vec<TipLanding>> {
        Ok(Vec::new())
    }

    fn exploration_families(&self) -> BTreeSet<String> {
        self.exploration.clone()
    }
}

struct World {
    hub: Arc<FakeHub>,
    git: Arc<FakeGit>,
    work: Arc<Work>,
}

impl World {
    fn new(checks: Vec<TipCheck>) -> World {
        Self::with(Work {
            listing: Mutex::new(TipSet {
                checks,
                ..TipSet::default()
            }),
            ..Work::default()
        })
    }

    fn with(work: Work) -> World {
        let world = World {
            hub: Arc::new(FakeHub::default()),
            git: Arc::new(FakeGit::default()),
            work: Arc::new(work),
        };
        world.git.set_tip("master", commit("aaaa000"));
        world
    }

    fn ctx(&self) -> Context {
        Context {
            config: Config::parse("ignite.toml", CONFIG).unwrap(),
            repo: PathBuf::from("/repo"),
            machine: MachineId::new("m-1").unwrap(),
            clock: Arc::new(FakeClock::new(Timestamp::EPOCH)),
            hub: self.hub.clone(),
            git: self.git.clone(),
            launcher: Arc::new(FakeLauncher::default()),
            builds: Arc::new(FakeBuilds::default()),
            session: None,
            tree: None,
        }
    }

    /// Stores `outcome` for `key` as machine `machine` ran it.
    fn store(&self, key: &ResultKey, outcome: Outcome, machine: &str) {
        self.hub
            .store(&[NewResult {
                key: key.clone(),
                outcome,
                machine: MachineId::new(machine).unwrap(),
                record: RecordId(1),
                output: None,
                cost: ResultCost::default(),
                areas: Vec::new(),
            }])
            .unwrap();
    }

    /// One candidate run at `bbbb000` on the machine `host` of the configuration.
    fn run_on(&self, host: &str) -> (ignite_core::protocol::hub::CandidateVerdict, Sent) {
        let work: Arc<dyn TipWork> = self.work.clone();
        run(&self.ctx(), &work, host, &commit("bbbb000")).unwrap()
    }
}

#[test]
fn a_commit_whose_every_family_passes_is_a_pass_and_is_stored() {
    let world = World::new(vec![
        check("unit", "a", 'a', None),
        check("unit", "b", 'b', None),
        check("lint", "c", 'c', None),
    ]);
    let cached = check("unit", "a", 'a', None);
    world.store(&cached.key, Outcome::Pass, "m-2");

    let (verdict, sent) = world.run_on("mac");

    assert_eq!(verdict.outcome, CandidateOutcome::Pass);
    assert_eq!(verdict.platform, Os::Macos);
    assert_eq!(verdict.commit, commit("bbbb000"));
    assert!(verdict.failing.is_empty() && verdict.missing.is_empty());
    assert_eq!(sent, Sent::Stored);
    assert_eq!(world.hub.candidate_verdicts(), vec![verdict.clone()]);
    // The stored pass is reused; the other checks run.
    let mut ran = world.work.ran();
    ran.sort();
    assert_eq!(ran, vec![name("lint:c"), name("unit:b")]);
    assert_eq!(super::run::reply(&verdict, &sent).exit, Exit::Success);
}

#[test]
fn a_failing_check_fails_the_verdict_and_files_one_regression_once() {
    let world = World::new(vec![
        check("unit", "a", 'a', None),
        check("unit", "b", 'b', None),
    ]);
    world
        .work
        .outcomes
        .lock()
        .unwrap()
        .insert(name("unit:b"), Outcome::Fail);
    world.hub.set_open_regressions(Vec::new());

    let (verdict, sent) = world.run_on("mac");

    assert_eq!(verdict.outcome, CandidateOutcome::Fail);
    assert_eq!(verdict.failing, vec![name("unit:b")]);
    assert_eq!(super::run::reply(&verdict, &sent).exit, Exit::CheckFailed);
    let filed = world.hub.regressions();
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].check, name("unit:b"));
    assert_eq!(filed[0].first_bad, commit("bbbb000"));
    assert_eq!(filed[0].output, "unit:b failed");

    // The hub now holds the regression open, so a second run at the commit files nothing more.
    world.hub.set_open_regressions(vec![OpenRegression {
        check: name("unit:b"),
        ticket: TicketId::new("tk.1").unwrap(),
        off: false,
    }]);
    let (again, _) = world.run_on("mac");
    assert_eq!(again.outcome, CandidateOutcome::Fail);
    assert_eq!(world.hub.regressions().len(), 1);
}

#[test]
fn a_pass_stored_without_a_platform_satisfies_windows() {
    let portable = check("unit", "a", 'a', None);
    let world = World::new(vec![portable.clone()]);
    world.store(&portable.key, Outcome::Pass, "m-mac");

    let (verdict, _) = world.run_on("windows");

    assert_eq!(verdict.outcome, CandidateOutcome::Pass);
    assert_eq!(verdict.platform, Os::Windows);
    assert!(world.work.ran().is_empty());
}

#[test]
fn a_family_keyed_by_platform_without_a_windows_pass_runs_on_windows() {
    let on_windows = check("native", "a", 'a', Some(Os::Windows));
    let mut on_mac = check("native", "a", 'a', Some(Os::Macos));
    on_mac.runnable = false;
    let world = World::new(vec![on_windows, on_mac.clone()]);
    // A pass on another platform does not stand for this one.
    world.store(&on_mac.key, Outcome::Pass, "m-mac");

    let (verdict, _) = world.run_on("windows");

    assert_eq!(verdict.outcome, CandidateOutcome::Pass);
    assert_eq!(world.work.ran(), vec![name("native:a")]);
}

#[test]
fn a_family_this_machine_does_not_run_makes_the_verdict_incomplete() {
    let mut foreign = check("client", "a", 'a', None);
    foreign.runnable = false;
    let work = Work {
        listing: Mutex::new(TipSet {
            checks: vec![check("unit", "a", 'a', None), foreign],
            unlisted: vec![Unlisted {
                name: name("render:listing"),
                family: "render".to_owned(),
                message: "this machine does not run render".to_owned(),
                reportable: false,
                platforms: Vec::new(),
            }],
            ..TipSet::default()
        }),
        ..Work::default()
    };
    let world = World::with(work);

    let (verdict, sent) = world.run_on("mac");

    assert_eq!(verdict.outcome, CandidateOutcome::Incomplete);
    assert_eq!(
        verdict.missing,
        vec!["client".to_owned(), "render".to_owned()]
    );
    assert!(verdict.failing.is_empty());
    assert_eq!(super::run::reply(&verdict, &sent).exit, Exit::CheckFailed);
}

#[test]
fn no_exploration_family_is_run_and_flaky_checks_are_skipped_and_listed() {
    let flaky = check("unit", "flaky", 'f', None);
    let work = Work {
        listing: Mutex::new(TipSet {
            checks: vec![check("unit", "a", 'a', None), check("fuzz", "x", 'e', None)],
            off: vec![flaky],
            ..TipSet::default()
        }),
        exploration: BTreeSet::from(["fuzz".to_owned()]),
        ..Work::default()
    };
    let world = World::with(work);

    let (verdict, _) = world.run_on("mac");

    assert_eq!(verdict.outcome, CandidateOutcome::Pass);
    assert_eq!(world.work.ran(), vec![name("unit:a")]);
    assert_eq!(verdict.skipped_flaky, vec![name("unit:flaky")]);
    assert!(!verdict.render().contains("fuzz"));
}

#[test]
fn a_hub_that_does_not_store_verdicts_or_cannot_be_reached_is_reported() {
    let world = World::new(vec![check("unit", "a", 'a', None)]);
    let (verdict, _) = world.run_on("mac");

    let not_stored = super::run::reply(&verdict, &Sent::NotStored);
    assert_eq!(not_stored.exit, Exit::Success);
    assert!(not_stored.text.contains("does not store"));
    let offline = super::run::reply(
        &verdict,
        &Sent::Failed(Error::Unreachable("connection refused".to_owned())),
    );
    assert_eq!(offline.exit, Exit::Unreachable);
}
