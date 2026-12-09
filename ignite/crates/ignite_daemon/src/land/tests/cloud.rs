//! A landing in a cloud container, whose one tree is its checkout: the real git, the real trees
//! (`Trees` of a checkout alone) and `CloudLandTrees`, with the fake hub and gate. Such a
//! landing has no landing tree, so it borrows the checkout for the checks that run at another
//! commit than the one the checkout holds, and the checkout must come back on the ticket's
//! branch, clean.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ignite_core::config::{Config, LandMode};
use ignite_core::fakes::{FakeBuilds, FakeClock, FakeHub, FakeLauncher};
use ignite_core::ids::{MachineId, SessionId, TreeId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::time::Timestamp;
use ignite_git::{GitCli, refs};

use super::fakes::{CacheGate, LeaseHub};
use super::{LandVerb, Landing, Records};
use crate::cloud_trees::CloudLandTrees;
use crate::land::env::{LandTrees, MachineTrees};
use crate::server::{Context, Verb};
use crate::trees::TreeLease;
use crate::trees::tests::Fixture;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

/// A container: a checkout holding the ticket's branch, and a landing over it.
struct Container {
    f: Fixture,
    lease: TreeLease,
    ctx: Context,
    hub: Arc<LeaseHub>,
    gate: Arc<CacheGate>,
    land: Arc<CloudLandTrees>,
    landing: Arc<Landing>,
    records: PathBuf,
}

impl Drop for Container {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.records);
    }
}

impl Container {
    /// Leases the checkout to `T.1` at the fixture's tip. The fixture's `main` is the
    /// integration branch.
    fn new(f: Fixture, checks: Vec<(&'static str, Vec<&'static str>)>) -> Container {
        let lease = f.lease("T.1", false);
        let mut config = Config::parse(
            "ignite.toml",
            r#"
            [repository]
            remote = "origin"
            staging = "main"
            master = "master"
            trees = "trees"
            checks = "checks"
            [hub]
            url = "http://localhost:1"
            project = "test"
            [gate]
            threshold = 0.004
            cap = 400
            [machine.local]
            ticket_trees = 1
            landing_trees = 0
            "#,
        )
        .unwrap();
        config.land.recheck_on_overlap = Vec::new();
        let clock = Arc::new(FakeClock::new(Timestamp::EPOCH));
        let hub = Arc::new(LeaseHub {
            hub: FakeHub::default(),
            clock: clock.clone(),
            regression_db: Mutex::new(Some(ignite_store::hub::open_in_memory().unwrap())),
            leases: Mutex::new(HashMap::new()),
            landed_down: AtomicBool::new(false),
            landing_regression_down: AtomicBool::new(false),
            cloud_baselines: Mutex::new(None),
            baseline_reports: Mutex::default(),
            attribution_status_down: AtomicBool::new(false),
            steal_after_acquire: AtomicBool::new(false),
            moves_to: Mutex::new(None),
            emergency_down: AtomicBool::new(false),
        });
        let gate = Arc::new(CacheGate {
            checks,
            ..CacheGate::default()
        });
        let land = Arc::new(CloudLandTrees::new(MachineTrees {
            trees: f.trees.clone(),
        }));
        let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let records = ignite_core::test_files::temp_dir()
            .join(format!("ignite-land-cloud-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&records);
        let pause_clock = clock.clone();
        let landing = Arc::new(Landing {
            trees: land.clone(),
            gate: gate.clone(),
            records: Records::new(&records),
            express: None,
            format: None,
            pause: Arc::new(move |seconds| pause_clock.advance(seconds)),
            emergency_db: None,
        });
        let ctx = Context {
            config,
            repo: f.repo.clone(),
            machine: MachineId::new("m-1").unwrap(),
            clock,
            hub: hub.clone(),
            git: Arc::new(GitCli {
                repo: f.repo.clone(),
                remote: "origin".to_owned(),
            }),
            launcher: Arc::new(FakeLauncher::default()),
            builds: Arc::new(FakeBuilds::default()),
            session: None,
            tree: None,
        };
        Container {
            f,
            lease,
            ctx,
            hub,
            gate,
            land,
            landing,
            records,
        }
    }

    fn land(&self) -> Reply {
        let session = SessionId::new("local_T_1").unwrap();
        let req = Request {
            verb: "land".to_owned(),
            args: vec!["-m".to_owned(), "the note".to_owned()],
            cwd: self.lease.path.clone(),
            session: Some(session.clone()),
            wait_s: 1,
            pid: None,
        };
        let mut ctx = self.ctx.clone();
        ctx.session = Some(session);
        ctx.tree = Some(TreeId::new(self.lease.tree.as_str()).unwrap());
        LandVerb {
            landing: self.landing.clone(),
        }
        .run(&ctx, &req)
    }

    /// The checkout is on the ticket's branch at `head`, with no edits, and no longer lent.
    fn assert_back_on_branch(&self, head: &ignite_core::ids::Commit) {
        let path = &self.lease.path;
        assert_eq!(
            refs::branch(path).unwrap().as_deref(),
            Some(self.lease.branch.as_str())
        );
        assert_eq!(&refs::head(path).unwrap(), head);
        assert_eq!(self.land.uncommitted(path).unwrap(), Vec::<String>::new());
        assert!(self.land.lent.lock().unwrap().is_none());
    }
}

/// A landing by verdict whose replay overlaps the commits landed since: the recheck runs in the
/// lent checkout and the landing pushes.
#[test]
fn an_overlapping_replay_is_rechecked_in_the_lent_checkout_and_pushed() {
    let mut f = Fixture::checkout_only(1);
    f.land_other(&[("a.txt", "top\nseparator\nbottom\n")], "the base");
    let mut container = Container::new(f, vec![("unit:a", vec!["a.txt"])]);
    container.ctx.config.land.mode = LandMode::Verdict;
    container.ctx.config.land.recheck_on_overlap = vec!["unit:a".parse().unwrap()];
    let path = container.lease.path.clone();
    let head = Fixture::edit(
        &path,
        &[("a.txt", "top\nextra top\nseparator\nbottom\n")],
        "the ticket's edit",
    );
    let other = container.f.land_other(
        &[("a.txt", "top\nseparator\nextra bottom\nbottom\n")],
        "another landing",
    );

    let reply = container.land();

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(reply.text.contains("recheck"), "{}", reply.text);
    // The recheck ran at the replay, in the checkout.
    let runs = container.gate.checks_runs.lock().unwrap().clone();
    assert!(runs.iter().any(|(tree, _)| *tree == path), "{runs:?}");
    // The push put the replayed commit on top of the other landing's commit.
    let pushed = container.ctx.git.tip("main").unwrap();
    assert_ne!(pushed, other);
    assert!(container.ctx.git.is_ancestor(&other, &pushed).unwrap());
    assert_eq!(container.hub.hub.landings().len(), 1);
    // A landing by verdict replays without checking anything out, so the branch is as it was.
    container.assert_back_on_branch(&head);
}

/// A gate whose check fails at the rebased commit: the baseline at the tip runs in the lent
/// checkout, finds the check failing there too, and the landing lands with it known to fail.
#[test]
fn a_failing_check_is_compared_with_the_tip_in_the_lent_checkout() {
    let mut f = Fixture::checkout_only(1);
    f.land_other(&[("b.txt", "broken\n")], "break b");
    let container = Container::new(f, vec![("unit:both", vec!["a.txt", "b.txt"])]);
    container
        .gate
        .broken_by
        .lock()
        .unwrap()
        .push(("unit:both", "b.txt", "broken\n"));
    let path = container.lease.path.clone();
    Fixture::edit(&path, &[("a.txt", "mine\n")], "the ticket's edit");

    let reply = container.land();

    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    assert!(
        reply.text.contains("they fail at the tip too: unit:both"),
        "{}",
        reply.text
    );
    let regressions = container.ctx.hub.open_regressions().unwrap();
    assert_eq!(regressions.len(), 1, "{regressions:?}");
    assert_eq!(regressions[0].check.as_str(), "unit:both");
    let runs = container.gate.checks_runs.lock().unwrap().clone();
    assert_eq!(runs, [(path.clone(), vec!["unit:both".to_owned()])]);
    // The branch was rebased onto the tip and pushed as it stood.
    let pushed = container.ctx.git.tip("main").unwrap();
    container.assert_back_on_branch(&pushed);
}
