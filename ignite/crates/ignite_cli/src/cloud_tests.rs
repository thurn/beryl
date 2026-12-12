//! A cloud session's first command and its ticket verbs against a real hub: a private listener,
//! where the test files the tickets and their attachments as the fleet would, and a cloud
//! listener, which is all the session talks to.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use ignite_core::config::Config;
use ignite_core::ids::TicketId;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::protocol::cloud::CloudProvider;
use ignite_core::time::SystemClock;
use ignite_core::traits::Clock;
use ignite_daemon::cloud::CloudDir;
use ignite_hub::server::{HubServer, RunningHub};
use ignite_store::hub::{self, cloud_tokens};

use super::start_with;
use crate::ticket::http::{CLOUD_REFUSAL, Failure, Hub};
use crate::ticket::{execute, parse};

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

const SESSION: &str = "cse_0123456789abcdefghijKLMN";

struct Hubs {
    dir: PathBuf,
    fleet: Hub,
    private: Option<RunningHub>,
    cloud: Option<RunningHub>,
}

impl Drop for Hubs {
    fn drop(&mut self) {
        self.private.take().unwrap().stop();
        self.cloud.take().unwrap().stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Hubs {
    fn start(name: &str) -> Hubs {
        let dir = ignite_core::test_files::temp_dir().join(format!("cli-cloud-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = hub::open(&dir.join("hub.sqlite")).unwrap();
        let token = hub::tokens::issue(&conn, &"m-1".parse().unwrap()).unwrap();
        let server = HubServer {
            config: Config::parse("ignite.toml", CONFIG).unwrap(),
            listen: "127.0.0.1:0".to_owned(),
            database: dir.join("hub.sqlite"),
            wordmark: None,
        };
        let private = server.start().unwrap();
        let fleet = Hub::new(
            &format!("http://{}", private.address()),
            "pj",
            Some(token),
            "fleet".to_owned(),
            Duration::ZERO,
        );
        Hubs {
            cloud: Some(server.start_cloud(dir.clone()).unwrap()),
            private: Some(private),
            fleet,
            dir,
        }
    }

    fn listener(&self) -> String {
        format!("http://{}", self.cloud.as_ref().unwrap().address())
    }

    /// Runs `ignite ticket <line>` as a fleet machine.
    fn fleet(&self, line: &str) -> Reply {
        run(&self.fleet, line)
    }

    fn create(&self, title: &str, parent: Option<&str>) -> String {
        let parent = parent.map_or_else(String::new, |id| format!(" --parent {id}"));
        let reply = self.fleet(&format!("create {title}{parent}"));
        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
        let id = &reply.json.unwrap()["results"][0]["id"];
        id.as_str().unwrap().to_owned()
    }

    fn attach(&self, ticket: &str, name: &str, bytes: &[u8]) {
        let file = self.dir.join(name);
        std::fs::write(&file, bytes).unwrap();
        let reply = self.fleet(&format!("attach {ticket} {} --no-comment", file.display()));
        assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    }

    /// Reserves `ticket` for the cloud, mints its code and registers the session that the
    /// launcher started for it, as dispatch and the launcher do.
    fn code_for(&self, ticket: &str) -> String {
        let conn = hub::open(&self.dir.join("hub.sqlite")).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO reservations (ticket, machine, session, expires_at)
             VALUES (?1, 'cloud', 'launcher', '2999-01-01T00:00:00Z')",
            [ticket],
        )
        .unwrap();
        let id = TicketId::new(ticket).unwrap();
        let code = cloud_tokens::mint_code(&conn, &id, SystemClock.now())
            .unwrap()
            .code;
        let session = SESSION.parse().unwrap();
        assert!(cloud_tokens::register_session(&conn, &id, &session, SystemClock.now()).unwrap());
        code
    }
}

fn run(hub: &Hub, line: &str) -> Reply {
    execute(hub, &parse(&format!("ignite ticket {line}"))).unwrap_or_else(Failure::into_reply)
}

fn cloud_hub(dir: &CloudDir) -> Hub {
    Hub::cloud(&dir.load().unwrap().unwrap(), Duration::ZERO)
}

#[test]
fn a_cloud_session_uses_the_ticket_verbs_and_a_bug_reports_files_through_the_cloud_listener() {
    let hubs = Hubs::start("reads");
    let epic = hubs.create("Reports", None);
    let bug = hubs.create("Doubled", Some(&epic));
    let other = hubs.create("Elsewhere", None);
    let report = json!({"summary": "drawn twice"}).to_string();
    hubs.attach(&bug, "report.json", report.as_bytes());
    hubs.attach(&epic, "plan.txt", b"the epic's plan\n");
    let dir = CloudDir {
        path: hubs.dir.join("run-ignite-cloud"),
    };

    let code = hubs.code_for(&bug);
    let started = start_with(&dir, &bug, &code, &hubs.listener(), |id| {
        run(&cloud_hub(&dir), &format!("show {id} --comments"))
    });
    assert_eq!(started.exit, Exit::Success, "{}", started.text);
    assert!(started.text.contains("Doubled"), "{}", started.text);
    assert!(started.text.contains(&format!("session {SESSION}")));
    assert!(
        started
            .text
            .contains("CLOUD-WORKER: working in a cloud container"),
        "{}",
        started.text
    );
    let saved = dir.load().unwrap().unwrap();
    assert_eq!(saved.tokens.ticket.as_str(), bug);
    assert_eq!(saved.listener, hubs.listener());

    // `just client bug` lists the report's attachments and fetches each by name.
    let hub = cloud_hub(&dir);
    let listed = run(&hub, &format!("attachment list {bug}"));
    assert_eq!(listed.exit, Exit::Success, "{}", listed.text);
    assert_eq!(
        listed.json.unwrap()["attachments"][0]["name"],
        "report.json"
    );
    let fetched = hubs.dir.join("fetched");
    let got = run(
        &hub,
        &format!("attachment get {bug} report.json -o {}", fetched.display()),
    );
    assert_eq!(got.exit, Exit::Success, "{}", got.text);
    assert_eq!(std::fs::read_to_string(&fetched).unwrap(), report);
    // An ancestor's attachment comes through the same route.
    let got = run(
        &hub,
        &format!("attachment get {epic} plan.txt -o {}", fetched.display()),
    );
    assert_eq!(got.exit, Exit::Success, "{}", got.text);
    assert_eq!(read(&fetched), "the epic's plan\n");

    // Any ticket reads, takes a comment, and a new ticket files, as on a fleet machine.
    let shown = run(&hub, &format!("show {other}"));
    assert_eq!(shown.exit, Exit::Success, "{}", shown.text);
    assert!(shown.text.contains("Elsewhere"), "{}", shown.text);
    let commented = run(&hub, &format!("comment {other} Seen-from-the-cloud"));
    assert_eq!(commented.exit, Exit::Success, "{}", commented.text);
    assert_eq!(commented.text, format!("commented on {other}"));
    let shown = hubs.fleet(&format!("show {other} --comments"));
    assert!(shown.text.contains("Seen-from-the-cloud"), "{}", shown.text);
    let filed = run(&hub, "create Found-while-working");
    assert_eq!(filed.exit, Exit::Success, "{}", filed.text);
    let filed = filed.json.unwrap()["results"][0]["id"].clone();
    let shown = hubs.fleet(&format!("show {}", filed.as_str().unwrap()));
    assert!(shown.text.contains("Found-while-working"), "{}", shown.text);
    // The session lowers its own ticket's reserve of unfiled work, and nothing else's.
    let lowered = run(&hub, &format!("update {bug} --unfiled-minutes 30"));
    assert_eq!(lowered.exit, Exit::Success, "{}", lowered.text);
    let shown = hubs.fleet(&format!("show {bug}"));
    assert!(
        shown.json.unwrap()["unfiled_minutes"] == 30,
        "{}",
        shown.text
    );
    let refused = run(&hub, &format!("update {other} --unfiled-minutes 30"));
    assert_ne!(refused.exit, Exit::Success, "{}", refused.text);
    let refused = run(&hub, &format!("update {bug} --allocation 3"));
    assert_ne!(refused.exit, Exit::Success, "{}", refused.text);
    // A ticket verb with no cloud route says so.
    let refused = run(&hub, "list");
    assert_eq!(refused.exit, Exit::Usage);
    assert_eq!(refused.text, CLOUD_REFUSAL);
}

#[test]
fn a_code_for_another_ticket_is_saved_and_named_and_a_retry_reuses_the_tokens() {
    let hubs = Hubs::start("other");
    let granted = hubs.create("Granted", None);
    let dir = CloudDir {
        path: hubs.dir.join("run-ignite-cloud"),
    };
    let code = hubs.code_for(&granted);
    let reply = start_with(&dir, "T999", &code, &hubs.listener(), |_| {
        unreachable!("the ticket is not shown")
    });
    assert_eq!(reply.exit, Exit::Usage);
    assert!(
        reply
            .text
            .contains(&format!("next     ignite start {granted}")),
        "{}",
        reply.text
    );
    assert!(dir.load().unwrap().is_some());
    // A code trades once, so a retry for the granted ticket claims it with the saved tokens.
    let again = start_with(&dir, &granted, &code, &hubs.listener(), |id| {
        Reply::text(Exit::Success, format!("claimed  {id}"))
    });
    assert_eq!(again.exit, Exit::Success, "{}", again.text);
    assert!(
        again
            .text
            .contains("uses the tokens an earlier start saved"),
        "{}",
        again.text
    );
    // The saved tokens are for the granted ticket only.
    let other = start_with(&dir, "T999", &code, &hubs.listener(), |_| unreachable!());
    assert_eq!(other.exit, Exit::Usage);
    assert!(other.text.contains("refused the code"), "{}", other.text);
}

#[test]
fn wake_notice_warns_cloud_sessions_before_long_verbs_block() {
    for verb in ["check", "land", "test"] {
        let notice = super::wake_notice(verb, CloudProvider::Claude).unwrap();
        assert!(notice.contains(&format!("ignite {verb}")), "{notice}");
        assert!(notice.contains("wake"), "{notice}");
        assert!(notice.contains("end your turn now"), "{notice}");
        assert!(notice.contains("Monitor"), "{notice}");
        // A Codex thread's shell stays attached, so it is told to wait instead.
        let codex = super::wake_notice(verb, CloudProvider::Codex).unwrap();
        assert!(codex.contains(&format!("ignite {verb}")), "{codex}");
        for phrase in [
            "Wait for it to exit in this turn",
            "Keep waiting after two hours from turn start while this attached verb reports progress",
            "The shell invocation has its own two-hour timeout",
            "If the shell tool returns while the verb runs, keep reading the same command",
            "Other commands have a two-hour allowance from turn start",
            "The work token expires 24 hours after claim",
        ] {
            assert!(codex.contains(phrase), "missing {phrase}: {codex}");
        }
        assert!(!codex.contains("end your turn now"), "{codex}");
    }
    assert!(super::wake_notice("status", CloudProvider::Claude).is_none());
    assert!(super::wake_notice("start", CloudProvider::Codex).is_none());
}

#[test]
fn a_long_verb_piped_through_a_filter_is_refused_with_what_to_run() {
    for verb in ["check", "land", "test"] {
        let refused = super::piped_refusal(verb, true, false, CloudProvider::Claude).unwrap();
        assert_eq!(refused.exit, Exit::Usage);
        assert!(refused.text.contains("| tail"), "{}", refused.text);
        assert!(refused.text.contains("no pipe"), "{}", refused.text);
        // Written to a file or a terminal, or as JSON for another program, it runs.
        assert!(super::piped_refusal(verb, false, false, CloudProvider::Claude).is_none());
        assert!(super::piped_refusal(verb, true, true, CloudProvider::Claude).is_none());
        // A Codex thread waits on the attached command, whatever reads its output.
        assert!(super::piped_refusal(verb, true, false, CloudProvider::Codex).is_none());
    }
    assert!(super::piped_refusal("status", true, false, CloudProvider::Claude).is_none());
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn a_hub_command_is_refused_with_how_to_hand_the_ticket_on() {
    let refused = super::hub_command_refusal(&["ledger", "--hours", "24"]).unwrap();
    assert_eq!(refused.exit, Exit::Usage);
    assert!(refused.text.contains("ignite ledger"), "{}", refused.text);
    assert!(refused.text.contains("--needs fleet"), "{}", refused.text);
    // The session's own ticket and the ticket verbs the cloud listener serves still run.
    for args in [
        &["ticket", "update", "TX1", "--estimate", "30"][..],
        &["ticket", "show", "TX1"],
        &["close", "-m", "done"],
        &["check"],
    ] {
        assert!(super::hub_command_refusal(args).is_none(), "{args:?}");
    }
}
