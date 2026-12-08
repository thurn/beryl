use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ignite_core::config::{CloudPool, Os};
use ignite_core::fakes::FakeClock;
use ignite_core::ids::{Commit, TicketId};
use ignite_core::protocol::cloud::CloudSessionRelease;
use ignite_core::protocol::hub::MachineRegister;
use ignite_core::protocol::tickets::{Status, TicketType};
use ignite_core::time::Timestamp;
use ignite_core::traits::Clock;
use ignite_store::hub::{self, fleet, tickets};
use rusqlite::{Connection, params};

use super::Upkeep;
use super::stuck::{HELD_SECONDS, STOPPED_SECONDS};
use super::tests::{apply, create};
use crate::routes::Request;
use crate::routes::dispatch::Routing;
use crate::staging_landings::StagingRepo;

struct GitRepos {
    root: PathBuf,
    hub_checkout: PathBuf,
    worker_checkout: PathBuf,
}

impl GitRepos {
    fn new(name: &str) -> Self {
        let root = ignite_core::test_files::temp_dir()
            .join(format!("ignite-hub-staging-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let remote = root.join("remote.git");
        let worker_checkout = root.join("worker");
        let hub_checkout = root.join("hub");
        fs::create_dir_all(&remote).unwrap();

        git(&remote, &["init", "--bare", "--quiet"]);
        git(
            &root,
            &[
                "clone",
                "--quiet",
                remote.to_str().unwrap(),
                worker_checkout.to_str().unwrap(),
            ],
        );
        git(&worker_checkout, &["checkout", "--quiet", "-b", "staging"]);
        fs::write(worker_checkout.join("README.md"), "init\n").unwrap();
        git(&worker_checkout, &["add", "README.md"]);
        git(&worker_checkout, &["commit", "--quiet", "-m", "init"]);
        git(&worker_checkout, &["push", "--quiet", "origin", "staging"]);

        git(
            &root,
            &[
                "clone",
                "--quiet",
                remote.to_str().unwrap(),
                hub_checkout.to_str().unwrap(),
            ],
        );

        Self {
            root,
            hub_checkout,
            worker_checkout,
        }
    }

    fn staging(&self) -> StagingRepo {
        StagingRepo {
            repo: self.hub_checkout.clone(),
            remote: "origin".to_owned(),
            staging: "staging".to_owned(),
            test_paths: Vec::new(),
        }
    }

    fn push_commit(&self, file: &str, message: &str) -> Commit {
        let path = self.worker_checkout.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, format!("{message}\n")).unwrap();
        git(&self.worker_checkout, &["add", file]);
        git(&self.worker_checkout, &["commit", "--quiet", "-m", message]);
        git(
            &self.worker_checkout,
            &["push", "--quiet", "origin", "staging"],
        );
        Commit::new(git(&self.worker_checkout, &["rev-parse", "HEAD"])).unwrap()
    }
}

impl Drop for GitRepos {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn file_ticket(conn: &mut Connection, title: &str, at: Timestamp) -> TicketId {
    apply(conn, vec![create(title, TicketType::Task, None, &[])], at)
        .remove(0)
        .parse()
        .unwrap()
}

fn claim_cloud(conn: &Connection, ticket: &TicketId, session: &str, at: Timestamp) {
    conn.execute(
        "UPDATE tickets
         SET status = 'in_progress', assignee = ?2, session = ?2, machine = ?3, claimed_at = ?4
         WHERE id = ?1",
        params![
            ticket.as_str(),
            session,
            format!("cloud-{session}"),
            at.to_string(),
        ],
    )
    .unwrap();
}

#[test]
fn a_stale_cloud_claim_whose_commit_reached_staging_is_closed_as_landed() {
    let repos = GitRepos::new("landed");
    let clock = FakeClock::new(Timestamp::EPOCH);
    let mut conn = hub::open_in_memory().unwrap();
    let id = file_ticket(&mut conn, "cloud work", clock.now());
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claim_cloud(&conn, &id, session, clock.now());

    let commit = repos.push_commit(
        "src/lib.rs",
        "feat: finish cloud work\n\n\
         Claude-Session: https://claude.ai/code/session_01AbCdEfGhIjKlMnOpQrStUv",
    );

    clock.advance(HELD_SECONDS + 1.0);
    let mut upkeep = Upkeep::new(None).unwrap().with_staging(repos.staging());
    let report = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert_eq!(report.landed_claims, vec![id.to_string()]);
    assert!(report.released_claims.is_empty(), "{report:?}");

    let loaded = tickets::load(&conn, id.as_str()).unwrap().unwrap();
    assert_eq!(loaded.status, Status::Closed);
    assert_eq!(loaded.landed_at, Some(clock.now()));
    let landed = loaded.landed.expect("landing recorded");
    assert_eq!(landed.commits, vec![commit]);
    assert_eq!(landed.files, vec!["src/lib.rs".to_owned()]);
    assert_eq!(landed.note, "feat: finish cloud work");
}

#[test]
fn a_stale_cloud_claim_with_no_commit_on_staging_is_still_released() {
    let repos = GitRepos::new("unlanded");
    let clock = FakeClock::new(Timestamp::EPOCH);
    let mut conn = hub::open_in_memory().unwrap();
    let id = file_ticket(&mut conn, "cloud work", clock.now());
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claim_cloud(&conn, &id, session, clock.now());

    repos.push_commit(
        "src/other.rs",
        "feat: another session\n\n\
         Claude-Session: https://claude.ai/code/session_99ZyXwVuTsRqPoNmLkJiHgFe",
    );

    clock.advance(HELD_SECONDS + 1.0);
    let mut upkeep = Upkeep::new(None).unwrap().with_staging(repos.staging());
    let first = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert!(first.landed_claims.is_empty(), "{first:?}");
    assert!(first.released_claims.is_empty(), "{first:?}");

    clock.advance(STOPPED_SECONDS);
    let second = upkeep.pass(&mut conn, clock.now()).unwrap();
    assert!(second.landed_claims.is_empty(), "{second:?}");
    assert_eq!(second.released_claims, vec![id.to_string()]);

    let loaded = tickets::load(&conn, id.as_str()).unwrap().unwrap();
    assert_eq!(loaded.status, Status::Open);
    assert_eq!(loaded.landed, None);
}

#[test]
fn a_cloud_session_release_closes_the_ticket_as_landed_when_staging_has_its_commit() {
    let repos = GitRepos::new("release-route");
    let clock = FakeClock::new(Timestamp::EPOCH);
    let mut conn = hub::open_in_memory().unwrap();
    let launcher_id = "m-1".parse().unwrap();
    let reg = MachineRegister {
        machine: launcher_id,
        name: "launcher".to_owned(),
        os: Os::Macos,
        cores: 8,
        memory_mb: 32768,
        families: Vec::new(),
        version: "1".to_owned(),
    };
    fleet::register(&conn, &reg, clock.now()).unwrap();
    let routing = Routing {
        cloud: Some(CloudPool {
            launcher: "launcher".to_owned(),
            environment: "env_test".to_owned(),
            repository: "https://example.com/repository".to_owned(),
            skips: BTreeMap::new(),
            refuse_paths: Vec::new(),
            offers: Vec::new(),
            cores: 4,
            tree_ceiling_gb: None,
            repack_paths: Vec::new(),
            reclaim: BTreeMap::new(),
            outside_reclaim: BTreeMap::new(),
            launch_tier: "haiku".to_owned(),
            program: "claude".to_owned(),
            listener: None,
            delegates: BTreeMap::new(),
            codex: None,
        }),
        ..Routing::default()
    };
    routing.publish(&conn).unwrap();

    let id = file_ticket(&mut conn, "cloud work", clock.now());
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claim_cloud(&conn, &id, session, clock.now());

    let commit = repos.push_commit(
        "src/fix.rs",
        "fix: cloud landing\n\n\
         Claude-Session: https://claude.ai/code/session_01AbCdEfGhIjKlMnOpQrStUv",
    );

    let body = serde_json::to_vec(&CloudSessionRelease {
        ticket: id.clone(),
        session: Some(session.parse().unwrap()),
        reason: "container reclaimed".to_owned(),
        saved: None,
        reservation_only: false,
    })
    .unwrap();
    let request = Request {
        method: "POST".to_owned(),
        path: "/cloud/sessions/release".to_owned(),
        query: Vec::new(),
        headers: Vec::new(),
        body,
        writer: Some(crate::auth::Writer {
            actor: "launcher".to_owned(),
            machine: "m-1".parse().unwrap(),
        }),
    };
    let response = crate::routes::dispatch::cloud_launch::handle_with_staging(
        &mut conn,
        &request,
        Some(&repos.staging()),
        clock.now(),
    )
    .expect("launcher route");
    assert_eq!(response.status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(reply["released"], false);

    let loaded = tickets::load(&conn, id.as_str()).unwrap().unwrap();
    assert_eq!(loaded.status, Status::Closed);
    let landed = loaded.landed.expect("landing recorded");
    assert_eq!(landed.commits, vec![commit]);
    assert_eq!(landed.files, vec!["src/fix.rs".to_owned()]);
}
