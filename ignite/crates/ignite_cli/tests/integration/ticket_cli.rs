//! The `ignite` executable's direct hub verbs, as separate processes against a hub in this process
//! like agents run them: the hub comes from `ignite.toml` above the working directory and the
//! token from `IGNITE_TOKEN`.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};

use ignite_core::config::Config;
use ignite_core::ids::CloudSessionId;
use ignite_core::protocol::cloud::{CLOUD_DIR_VARIABLE, CloudSessionFile, ExchangeReply};
use ignite_core::time::Timestamp;
use ignite_daemon::cloud::CloudDir;
use ignite_hub::server::HubServer;
use ignite_store::hub;
use serde_json::Value;

use super::bin::ignite_bin;

fn config(address: std::net::SocketAddr) -> String {
    format!(
        r#"
[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = "trees"
checks = "checks"

[hub]
url = "http://{address}"
project = "pj"

[gate]
threshold = 0.004
cap = 400

[machine.m1]
os = "macos"
"#
    )
}

fn ignite(dir: &Path, token: &str, args: &[&str]) -> Command {
    let mut command = ignite_bin();
    command
        .current_dir(dir)
        .env("IGNITE_TOKEN", token)
        .env("IGNITE_RETRY_FOR_S", "0")
        .arg("--json")
        .arg("ticket")
        .args(args);
    command
}

fn json(output: &Output) -> Value {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

/// A hub in this process and a directory whose `ignite.toml` points at it, with a token.
fn hub_in_dir(name: &str) -> (std::path::PathBuf, String, ignite_hub::server::RunningHub) {
    let dir = ignite_core::test_files::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let conn = hub::open(&dir.join("hub.sqlite")).unwrap();
    let token = hub::tokens::issue(&conn, &"m-1".parse().unwrap()).unwrap();
    drop(conn);
    // The server needs a valid config to start; its own address is only known afterwards.
    let placeholder = config("127.0.0.1:1".parse().unwrap());
    let running = HubServer {
        config: Config::parse("ignite.toml", &placeholder).unwrap(),
        listen: "127.0.0.1:0".to_owned(),
        database: dir.join("hub.sqlite"),
        wordmark: None,
    }
    .start()
    .unwrap();
    std::fs::write(dir.join("ignite.toml"), config(running.address())).unwrap();
    (dir, token, running)
}

#[test]
fn a_ticket_write_ignores_the_test_runners_cloud_session() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let cloud = CloudDir {
        path: ignite_core::test_files::temp_dir().join("runners-cloud-session"),
    };
    let session = CloudSessionId::new("cse_01AbCdEfGhIjKlMnOpQrStUv").unwrap();
    cloud
        .save(&CloudSessionFile {
            listener: format!("http://{}", listener.local_addr().unwrap()),
            tokens: ExchangeReply {
                machine: format!("cloud-{session}"),
                session,
                ticket: "T1.2".parse().unwrap(),
                work_token: "fake-work-token".to_owned(),
                work_expires_at: Timestamp::EPOCH,
                report_token: "fake-report-token".to_owned(),
                report_expires_at: Timestamp::EPOCH,
            },
        })
        .unwrap();

    // Give just this child test an inherited session. The other tests run in parallel.
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "ticket_cli::write_a_ticket_in_a_test_hub",
            "--ignored",
            "--nocapture",
        ])
        .env(CLOUD_DIR_VARIABLE, &cloud.path)
        .env("IGNITE_SESSION", "s-runner")
        .env("CLAUDE_CODE_HOST_SESSION_ID", "s-host")
        .env("CLAUDE_CODE_SESSION_ID", "s-claude")
        .env("CODEX_THREAD_ID", "s-codex")
        .env("ANTIGRAVITY_CONVERSATION_ID", "s-antigravity")
        .output()
        .unwrap();
    let connection = listener.accept();
    assert!(
        matches!(&connection, Err(error) if error.kind() == ErrorKind::WouldBlock),
        "the CLI connected to the inherited cloud listener: {connection:?}"
    );
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("wrote the test ticket"),
        "{output:?}"
    );
}

#[test]
#[ignore = "run in a child test process with an inherited cloud session"]
fn write_a_ticket_in_a_test_hub() {
    let (dir, token, running) = hub_in_dir("ignite-cli-isolated");
    let created = json(
        &ignite(&dir, &token, &["create", "Isolated"])
            .output()
            .unwrap(),
    );
    let id = created["results"][0]["id"].as_str().unwrap();
    let shown = json(&ignite(&dir, &token, &["show", id]).output().unwrap());
    assert_eq!(shown["title"], "Isolated");
    assert_eq!(shown["created_by"], "ignite");
    running.stop();
    std::fs::remove_dir_all(dir).unwrap();
    println!("wrote the test ticket");
}

#[test]
fn another_process_closing_a_ticket_ends_a_waiting_process() {
    let (dir, token, running) = hub_in_dir("ignite-cli-bin");
    let created = json(
        &ignite(&dir, &token, &["create", "Waited"])
            .output()
            .unwrap(),
    );
    let id = created["results"][0]["id"].as_str().unwrap().to_owned();
    let waiting = ignite(
        &dir,
        &token,
        &["wait", &id, "--status", "closed", "--timeout", "60"],
    )
    .stdout(std::process::Stdio::piped())
    .spawn()
    .unwrap();
    // The waiting process cannot finish before this close: the ticket is open until it lands.
    let closed = ignite(&dir, &token, &["close", &id, "--reason", "done"])
        .output()
        .unwrap();
    json(&closed);
    let output = waiting.wait_with_output().unwrap();
    assert_eq!(json(&output)["status"], "closed");

    let timed_out = ignite(
        &dir,
        &token,
        &["wait", &id, "--status", "open", "--timeout", "0"],
    )
    .output()
    .unwrap();
    assert_eq!(
        timed_out.status.code(),
        Some(5),
        "a wait that runs out exits 5"
    );
    running.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_follow_up_depends_on_the_filers_unlanded_ticket_unless_independent_or_automatic() {
    let (dir, token, running) = hub_in_dir("ignite-cli-follow-up");
    let as_session = |args: &[&str]| {
        let mut command = ignite(&dir, &token, args);
        command.env("IGNITE_SESSION", "s-filer");
        command.output().unwrap()
    };
    let held = json(&as_session(&["create", "Held"]))["results"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    json(&as_session(&["claim", &held]));

    let follow_up = json(&as_session(&["create", "Follow-up"]));
    assert_eq!(follow_up["filer_dependencies"][0]["on"], held.as_str());
    let text = ignite_cli_text(&dir, &token, &["create", "Follow-up text"]);
    assert!(text.contains(&format!("depends on {held}")), "{text}");
    assert!(text.contains("--independent"), "{text}");

    for flag in ["--independent", "--automatic"] {
        let reply = json(&as_session(&["create", "Free", flag]));
        assert!(reply.get("filer_dependencies").is_none(), "{flag}: {reply}");
    }
    running.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The text reply of `ignite ticket <args>` as the session that holds the ticket.
fn ignite_cli_text(dir: &Path, token: &str, args: &[&str]) -> String {
    let mut command = ignite_bin();
    command
        .current_dir(dir)
        .env("IGNITE_TOKEN", token)
        .env("IGNITE_RETRY_FOR_S", "0")
        .env("IGNITE_SESSION", "s-filer")
        .arg("ticket")
        .args(args);
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn fleet_edits_are_visible_in_the_cli_and_preserve_other_fields() {
    let (dir, token, running) = hub_in_dir("ignite-cli-fleet");
    let fleet = |args: &[&str]| {
        ignite_bin()
            .current_dir(&dir)
            .env("IGNITE_TOKEN", &token)
            .env("IGNITE_RETRY_FOR_S", "0")
            .arg("fleet")
            .args(args)
            .output()
            .unwrap()
    };
    let saved = json(&fleet(&["provider", "codex", "--share", "50", "--json"]));
    assert_eq!(saved["providers"]["codex"]["share"], 50);
    assert_eq!(saved["providers"]["codex"]["stop_percent"], 99);
    assert_eq!(saved["providers"]["codex"]["enabled"], true);

    let text = fleet(&[]);
    assert_eq!(text.status.code(), Some(0), "{text:?}");
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("provider codex: on, share 50, stop at 99%")
    );

    let saved = json(&fleet(&[
        "machine",
        "m1",
        "--trees-root",
        "/Volumes/Project Trees/trees",
        "--tree-space-gb",
        "480",
        "--tree-ceiling-gb",
        "100",
        "--json",
    ]));
    let machine = &saved["machines"]["m1"];
    assert_eq!(machine["trees_root"], "/Volumes/Project Trees/trees");
    assert_eq!(machine["tree_space_gb"], 480);
    assert_eq!(machine["tree_ceiling_gb"], 100);
    let text = String::from_utf8(fleet(&[]).stdout).unwrap();
    assert!(text.contains(
        "trees root /Volumes/Project Trees/trees, tree space (GB) 480, tree ceiling 100 GB"
    ));

    let help = String::from_utf8(fleet(&["machine", "--help"]).stdout).unwrap();
    assert!(!help.contains("--disk-cap-gb"));
    let rejected = fleet(&["machine", "m1", "--tree-space-gb", "auto"]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(
        String::from_utf8(rejected.stdout)
            .unwrap()
            .contains("requires a recent tree volume report")
    );

    let saved = json(&fleet(&[
        "machine",
        "m1",
        "--state",
        "checks-only",
        "--json",
    ]));
    assert_eq!(saved["machines"]["m1"]["state"], "checks-only");
    assert_eq!(saved["machines"]["m1"]["tree_space_gb"], 480);
    assert_eq!(saved["providers"]["codex"]["share"], 50);

    let saved = json(&fleet(&[
        "machine",
        "m1",
        "--state",
        "active",
        "--trees-root",
        "default",
        "--json",
    ]));
    assert_eq!(saved["machines"]["m1"]["state"], "active");
    assert!(saved["machines"]["m1"]["trees_root"].is_null());
    assert_eq!(saved["machines"]["m1"]["tree_ceiling_gb"], 100);

    running.stop();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn artifact_put_streams_a_file_to_the_hub_and_list_shows_it() {
    let (dir, token, running) = hub_in_dir("ignite-cli-artifact");
    let artifact = |args: &[&str]| {
        ignite_bin()
            .current_dir(&dir)
            .env("IGNITE_TOKEN", &token)
            .env("IGNITE_RETRY_FOR_S", "0")
            .args(["--json", "artifact"])
            .args(args)
            .output()
            .unwrap()
    };
    let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let file = dir.join("build.tar.zst");
    std::fs::write(&file, &bytes).unwrap();
    let file = file.to_str().unwrap();
    let put = json(&artifact(&["put", file, "--name", "oracles-ab12.tar.zst"]));
    assert_eq!(put["bytes"], 200_000);
    // The hub serves what it stored, so the stored file is what a download returns.
    let stored = std::fs::read(dir.join("artifacts").join("oracles-ab12.tar.zst")).unwrap();
    assert!(stored == bytes, "the stored artifact differs from the file");
    let list = json(&artifact(&["list"]));
    assert_eq!(list["artifacts"][0]["name"], "oracles-ab12.tar.zst");
    // A bad name is refused before anything is sent.
    let refused = artifact(&["put", file]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    running.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
