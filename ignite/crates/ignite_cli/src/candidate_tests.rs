//! `ignite candidate status` and `size` against a real hub on a random local port, with its
//! database in a temporary directory.

use std::time::Duration;

use clap::Parser;

use ignite_core::config::{Config, Os};
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::protocol::hub::{CandidateOutcome, CandidateVerdict};
use ignite_hub::server::HubServer;
use ignite_store::hub::{self, candidates};

use super::{CandidateArgs, execute};
use crate::args::{Cli, Command};
use crate::ticket::Hub;

const CONFIG: &str = r#"
[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = "trees"
checks = "checks"

[hub]
url = "http://127.0.0.1:0"
project = "pj"

[gate]
threshold = 0.004
cap = 400

[machine.m1]
os = "macos"
ticket_trees = 1
landing_trees = 1
trees_disk_gb = 10
floor = { batch = 1, tip = 1 }
"#;

const COMMIT: &str = "abcd1234abcd1234abcd1234abcd1234abcd1234";

fn run(hub: &Hub, line: &str, here: Os) -> Reply {
    let Command::Candidate(CandidateArgs {
        command: Some(command),
        ..
    }) = Cli::try_parse_from(line.split_whitespace())
        .unwrap()
        .command
    else {
        panic!("not a candidate subcommand: {line}");
    };
    execute(hub, &command, &[Os::Macos, Os::Windows], Some(here))
        .unwrap_or_else(crate::ticket::Failure::into_reply)
}

fn verdict(platform: Os, outcome: CandidateOutcome) -> CandidateVerdict {
    CandidateVerdict {
        commit: COMMIT.parse().unwrap(),
        platform,
        outcome,
        failing: if outcome == CandidateOutcome::Fail {
            vec!["unit:broken".parse().unwrap()]
        } else {
            Vec::new()
        },
        skipped_flaky: Vec::new(),
        missing: Vec::new(),
        machine: "m-1".parse().unwrap(),
        started: None,
        at: "2026-12-01T09:00:00Z".parse().unwrap(),
    }
}

#[test]
fn a_bare_commit_still_goes_to_the_daemon() {
    let Command::Candidate(args) = Cli::try_parse_from(["ignite", "candidate", "staging"])
        .unwrap()
        .command
    else {
        panic!("not candidate");
    };
    assert!(args.command.is_none());
    assert_eq!(args.commit.as_deref(), Some("staging"));
}

#[test]
fn status_exits_zero_only_when_this_platform_passed() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-cli-candidate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let database = dir.join("hub.sqlite");
    let conn = hub::open(&database).unwrap();
    let token = hub::tokens::issue(&conn, &"m-1".parse().unwrap()).unwrap();
    let running = HubServer {
        config: Config::parse("ignite.toml", CONFIG).unwrap(),
        listen: "127.0.0.1:0".to_owned(),
        database: database.clone(),
        wordmark: None,
    }
    .start()
    .unwrap();
    let client = |token: Option<String>| {
        Hub::new(
            &format!("http://{}", running.address()),
            "pj",
            token,
            "local_abc".to_owned(),
            Duration::ZERO,
        )
    };
    let reader = client(None);
    let status = format!("ignite candidate status {COMMIT}");

    // Nothing stored: both platforms are "not run", and neither passed.
    let none = run(&reader, &status, Os::Macos);
    assert_eq!(none.exit, Exit::CheckFailed, "{}", none.text);
    assert_eq!(
        none.text,
        format!("candidate {COMMIT} on macos: not run\ncandidate {COMMIT} on windows: not run")
    );

    candidates::record(&conn, &verdict(Os::Macos, CandidateOutcome::Pass)).unwrap();
    candidates::record(&conn, &verdict(Os::Windows, CandidateOutcome::Fail)).unwrap();
    let mac = run(&reader, &status, Os::Macos);
    assert_eq!(mac.exit, Exit::Success, "{}", mac.text);
    assert!(
        mac.text.contains(&format!(
            "candidate {COMMIT} on windows: fail\nfailed   unit:broken"
        )),
        "{}",
        mac.text
    );
    let windows = run(&reader, &status, Os::Windows);
    assert_eq!(windows.exit, Exit::CheckFailed, "{}", windows.text);

    // A size report needs the write token, and then shows in the status.
    let report = dir.join("size.json");
    std::fs::write(
        &report,
        r#"{"files": [{"path": "game.dylib", "raw": 300, "compressed": 120},
                      {"path": "cards.tsv", "raw": 100, "compressed": 30, "group": "base"}]}"#,
    )
    .unwrap();
    let size = format!(
        "ignite candidate size {COMMIT} --platform macos-arm64 {}",
        report.display()
    );
    let refused = run(&reader, &size, Os::Macos);
    assert_eq!(refused.exit, Exit::Usage, "{}", refused.text);
    let stored = run(&client(Some(token)), &size, Os::Macos);
    assert_eq!(stored.exit, Exit::Success, "{}", stored.text);
    let mac = run(&reader, &status, Os::Macos);
    assert!(
        mac.text
            .contains("size     2 files, 400 bytes, 150 compressed"),
        "{}",
        mac.text
    );

    running.stop();
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}
