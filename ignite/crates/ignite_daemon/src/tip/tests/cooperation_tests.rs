use std::fs::{self, File};
use std::path::Path;
use std::time::Duration;

use ignite_core::protocol::hub::{MachineRegister, MachineRegistered};
use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields};
use ignite_core::tipround::UNMEASURED_BATCH;
use ignite_core::traits::Error;
use ignite_hub::server::{HubServer, RunningHub};
use ignite_hub::upkeep::backup;
use ignite_store::hub::{self, feed};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;
use crate::hubclient::HubClient;

#[test]
fn two_machines_never_run_the_same_batch() {
    let world = World::new();
    let tip = commit("bbbb000");
    world.land(&tip);
    let checks: Vec<TipCheck> = (0..UNMEASURED_BATCH + 10)
        .map(|i| {
            let mut c = check(&format!("t{i:03}"), 'c');
            c.key.hash = InputHash::new(format!("{i:064x}")).unwrap();
            c
        })
        .collect();
    world.work.set_checks(&tip, checks);
    // Machine m-2 has claimed the first batch and is still running it.
    let first = TipClaim {
        commit: tip.clone(),
        family: "unit".to_owned(),
        batch: 0,
        machine: MachineId::new("m-2").unwrap(),
    };
    assert!(world.hub.tip_claim(&first).unwrap().granted);

    let one = world.verifier().verify(&world.ctx("m-1"), &tip).unwrap();
    let TipOutcome::Waiting {
        checks: waiting, ..
    } = one
    else {
        panic!("expected m-1 to wait, got {one:?}");
    };
    assert_eq!(waiting.len(), UNMEASURED_BATCH);
    assert_eq!(world.master(), commit("aaaa000"));

    let two = world.verifier().verify(&world.ctx("m-2"), &tip).unwrap();
    assert_eq!(two, TipOutcome::Verified);
    assert_eq!(world.master(), tip);

    let runs = world.work.runs();
    let ran_by = |machine: &str| -> Vec<CheckName> {
        runs.iter()
            .filter(|r| r.0.as_str() == machine)
            .flat_map(|r| r.2.clone())
            .collect()
    };
    let (by_one, by_two) = (ran_by("m-1"), ran_by("m-2"));
    assert_eq!(by_one.len(), 10);
    assert_eq!(by_two.len(), UNMEASURED_BATCH);
    assert!(by_one.iter().all(|c| !by_two.contains(c)));
}

fn serve(config: &Config, database: &Path) -> RunningHub {
    HubServer {
        config: config.clone(),
        listen: "127.0.0.1:0".to_owned(),
        database: database.to_owned(),
        wordmark: None,
    }
    .start()
    .unwrap()
}

fn client(config: &Config, hub: &RunningHub, identity: &MachineRegistered) -> HubClient {
    let mut config = config.hub.clone();
    config.url = format!("http://{}", hub.address());
    let mut client = HubClient::new(&config, &identity.token, identity.machine.as_str());
    client.retries = 0;
    client.restart_window = Duration::ZERO;
    client
}

fn register(config: &Config, hub: &RunningHub, id: &str) -> MachineRegistered {
    let machine = MachineId::new(id).unwrap();
    let registration = client(
        config,
        hub,
        &MachineRegistered {
            machine: machine.clone(),
            token: String::new(),
        },
    );
    registration
        .register(&MachineRegister {
            machine,
            name: id.to_owned(),
            os: Os::Macos,
            cores: 1,
            memory_mb: 1024,
            families: vec!["first".to_owned(), "unit".to_owned()],
            version: "test".to_owned(),
        })
        .unwrap()
}

/// Restore the archive into a fresh service directory, as the migration procedure does.
fn restore(snapshot: &Path, database: &Path) {
    let manifest: Value =
        serde_json::from_reader(File::open(snapshot.join("manifest.json")).unwrap()).unwrap();
    zstd::stream::copy_decode(
        File::open(snapshot.join("hub.sqlite.zst")).unwrap(),
        File::create_new(database).unwrap(),
    )
    .unwrap();
    let mut sha = Sha256::new();
    std::io::copy(&mut File::open(database).unwrap(), &mut sha).unwrap();
    assert_eq!(manifest["sha256"], format!("{:x}", sha.finalize()));
    let restored = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let integrity: String = restored
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    assert_eq!(manifest["seq"], feed::current(&restored).unwrap().0);
}

#[test]
fn two_verifiers_publish_a_passing_tip_after_hub_migration() {
    let world = World::new();
    let config = Config::parse("ignite.toml", CONFIG).unwrap();
    let dir = ignite_core::test_files::temp_dir().join("hub-migration");
    let source_dir = dir.join("source");
    let target_dir = dir.join("replacement");
    fs::create_dir_all(&source_dir).unwrap();
    fs::create_dir_all(&target_dir).unwrap();
    let source_db = source_dir.join("hub.db");
    let target_db = target_dir.join("hub.db");

    let original = serve(&config, &source_db);
    let original_address = original.address();
    let first = register(&config, &original, "m-1");
    let second = register(&config, &original, "m-2");
    let original_client = client(&config, &original, &first);
    let ticket = original_client
        .batch(&BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Create {
                fields: TicketFields {
                    title: Some("Work remaining at cutover".to_owned()),
                    ..TicketFields::default()
                },
                parent: None,
                deps: Vec::new(),
                request_key: None,
            }],
        })
        .unwrap()
        .results
        .remove(0)
        .id;
    drop(original_client);
    // Probe through a fresh HTTP connection after stopping the original listener.
    let original_probe = client(&config, &original, &first);
    let snapshot = backup::snapshot(
        &hub::open(&source_db).unwrap(),
        &source_dir.join("backups"),
        Timestamp::EPOCH,
    )
    .unwrap();
    original.stop();

    restore(&snapshot, &target_db);
    let replacement = serve(&config, &target_db);
    assert_ne!(replacement.address(), original_address);
    let first_client = Arc::new(client(&config, &replacement, &first));
    let second_client = Arc::new(client(&config, &replacement, &second));
    assert_eq!(first_client.ticket(&ticket).unwrap().ticket.id, ticket);

    let tip = commit("bbbb000");
    world.land(&tip);
    let mut first_check = check("first", 'a');
    first_check.check = name("first:check");
    first_check.key.check = first_check.check.clone();
    first_check.family = "first".to_owned();
    let second_check = check("second", 'b');
    world
        .work
        .set_checks(&tip, vec![first_check.clone(), second_check.clone()]);
    let first_claim = TipClaim {
        commit: tip.clone(),
        family: first_check.family.clone(),
        batch: 0,
        machine: first.machine.clone(),
    };
    assert!(matches!(
        original_probe.tip_claim(&first_claim),
        Err(Error::Unreachable(_))
    ));
    assert!(first_client.tip_claim(&first_claim).unwrap().granted);

    let mut second_ctx = world.ctx(second.machine.as_str());
    second_ctx.hub = second_client.clone();
    let outcome = world.verifier().verify(&second_ctx, &tip).unwrap();
    assert!(matches!(outcome, TipOutcome::Waiting { .. }), "{outcome:?}");
    assert_ne!(world.master(), tip);

    let mut first_ctx = world.ctx(first.machine.as_str());
    first_ctx.hub = first_client;
    let outcome = world.verifier().verify(&first_ctx, &tip).unwrap();
    assert_eq!(outcome, TipOutcome::Verified);
    assert_eq!(world.master(), tip);
    let results = second_client
        .lookup(&[first_check.key, second_check.key])
        .unwrap();
    for (result, machine) in results.into_iter().zip([first.machine, second.machine]) {
        let result = result.expect("the replacement has the passing result");
        assert_eq!(result.machine, machine);
        assert_eq!(result.outcome, Outcome::Pass);
    }

    let conn = hub::open(&target_db).unwrap();
    let state: String = conn
        .query_row(
            "SELECT state FROM tips WHERE commit_sha = ?1",
            [tip.as_str()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(state, "verified");
    drop(conn);
    replacement.stop();
    fs::remove_dir_all(dir).unwrap();
}
