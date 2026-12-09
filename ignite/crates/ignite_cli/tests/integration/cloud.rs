//! Cloud sessions end to end: the real `ignite` executable in a container's checkout, with the
//! daemon running inside each command, against a real hub whose cloud listener is all the
//! session reaches.
//!
//! The repository's `ignite.toml` names a hub address where a listener only counts
//! connections, so any request the session sent to the hub's private API would be counted.
//! The bare remote's `update` hook logs every ref a push changes, marked with whether the
//! pushing process came from the test container or the hub running in the test process.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ignite_core::config::Config;
use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields};
use ignite_core::time::SystemClock;
use ignite_core::traits::Clock;
use ignite_hub::server::{HubServer, RunningHub};
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::{self, cloud_tokens, tickets};

mod skips;

const SESSION: &str = "cse_0123456789abcdefghijKLMN";
const OTHER_SESSION: &str = "cse_9876543210abcdefghijKLMN";
// The test runner may already have its own IGNITE_CLOUD_DIR, so only mark the test container.
const CONTAINER_MARKER: &str = "IGNITE_TEST_CLOUD_CLIENT";

/// Two families check `alpha`; the cloud runs only `core`.
const MANIFEST: &str = r#"[family.core]
kind = "regression"
adapter = "jsonl"
platforms = "any"
always = true
list = '{adapter} list'
run = '{adapter} run {checks}'
inputs = ["crate:alpha"]

[family.native]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = '{adapter} list'
run = '{adapter} run {checks}'
inputs = ["crate:alpha"]
"#;

fn config(url: &str) -> String {
    format!(
        r#"[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = ".trees"
checks = "checks"
saved = "refs/ignite/tickets/"

[hub]
url = "{url}"
project = "e2e"

[gate]
threshold = 1000000000.0
cap = 400

[pool.cloud]
launcher = "alpha"
environment = "env_test"
repository = "https://example.invalid/repo"
skips = {{ native = "runs only on the fleet" }}
launch_tier = "light"
"#
    )
}

struct Cloud {
    root: PathBuf,
    remote: PathBuf,
    hub: Option<RunningHub>,
    /// Connections to the address `ignite.toml` gives for the hub's private API.
    private_calls: Arc<AtomicUsize>,
}

impl Drop for Cloud {
    fn drop(&mut self) {
        if let Some(hub) = self.hub.take() {
            hub.stop();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Cloud {
    fn new(name: &str) -> Cloud {
        let root = ignite_core::test_files::temp_dir().join(format!("icl-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let private = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", private.local_addr().unwrap());
        let private_calls = Arc::new(AtomicUsize::new(0));
        let counted = private_calls.clone();
        std::thread::spawn(move || {
            for stream in private.incoming() {
                counted.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            }
        });
        let remote = root.join("origin.git");
        git(
            &root,
            &["init", "-q", "--bare", "-b", "staging", "origin.git"],
        );
        let hook = remote.join("hooks").join("update");
        let log = root.join("pushes.log");
        std::fs::write(
            &hook,
            format!(
                "#!/bin/sh\necho \"$1 $2 $3 ${{{CONTAINER_MARKER}:+session}}\" >> '{}'\n",
                log.display()
            ),
        )
        .unwrap();
        make_executable(&hook);
        let seed = root.join("seed");
        write_repository(&seed, &url);
        git(&seed, &["init", "-q", "-b", "staging"]);
        identify(&seed);
        run(
            &seed,
            "cargo",
            &["generate-lockfile", "--offline", "--quiet"],
        );
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "seed"]);
        git(
            &seed,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(
            &seed,
            &["push", "-q", "origin", "staging", "staging:master"],
        );
        let hub_checkout = clone(&root, &remote, "hub-checkout");
        let server = HubServer {
            config: Config::parse("ignite.toml", &config(&url)).unwrap(),
            listen: "127.0.0.1:0".to_owned(),
            database: root.join("hub.db"),
            wordmark: None,
        };
        // The private listener seeds the hub's database; the session never learns its address.
        server.start().unwrap().stop();
        let cloud = server.start_cloud(hub_checkout).unwrap();
        let _ = std::fs::remove_file(&log);
        Cloud {
            root,
            remote,
            hub: Some(cloud),
            private_calls,
        }
    }

    fn listener(&self) -> String {
        format!("http://{}", self.hub.as_ref().unwrap().address())
    }

    /// A new ticket, reserved for the cloud as dispatch reserves it, with a code minted and the
    /// session registered by the launcher.
    fn reserved(&self, title: &str, session: &str) -> (TicketId, String) {
        let mut conn = hub::open(&self.root.join("hub.db")).unwrap();
        let now = SystemClock.now();
        let request = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Create {
                fields: TicketFields {
                    title: Some(title.to_owned()),
                    ..TicketFields::default()
                },
                parent: None,
                deps: Vec::new(),
                request_key: None,
            }],
        };
        let BatchOutcome::Applied(reply) =
            batch::apply(&mut conn, &request, "tester", "m-1", now).unwrap()
        else {
            panic!("the ticket was not created");
        };
        let id = reply.results[0].id.clone();
        conn.execute(
            "INSERT INTO reservations (ticket, machine, session, expires_at, code)
             VALUES (?1, 'cloud', 'launcher', '2999-01-01T00:00:00Z', 'rc1')",
            [id.as_str()],
        )
        .unwrap();
        let code = cloud_tokens::mint_code(&conn, &id, now).unwrap().code;
        let session = CloudSessionId::new(session).unwrap();
        assert!(cloud_tokens::register_session(&conn, &id, &session, now).unwrap());
        (id, code)
    }

    /// A container: its own clone of the remote, home folder and cloud folder.
    fn container(&self, name: &str) -> Container {
        Container {
            checkout: clone(&self.root, &self.remote, name),
            home: self.root.join(format!("h-{name}")),
            cloud_dir: self.root.join(format!("c-{name}")),
        }
    }

    fn ticket(&self, id: &TicketId) -> serde_json::Value {
        let detail = tickets::get(
            &hub::open(&self.root.join("hub.db")).unwrap(),
            id.as_str(),
            true,
            false,
            SystemClock.now(),
        )
        .unwrap()
        .unwrap();
        serde_json::to_value(detail).unwrap()
    }

    /// Every ref update the remote received: the ref, the new commit, and whether the
    /// session pushed it.
    fn pushes(&self) -> Vec<(String, String, bool)> {
        std::fs::read_to_string(self.root.join("pushes.log"))
            .unwrap_or_default()
            .lines()
            .map(|line| {
                let parts: Vec<&str> = line.split(' ').collect();
                (
                    parts[0].to_owned(),
                    parts[2].to_owned(),
                    parts.get(3) == Some(&"session"),
                )
            })
            .collect()
    }

    fn remote_rev(&self, name: &str) -> String {
        stdout(&git(&self.remote, &["rev-parse", name]))
    }
}

struct Container {
    checkout: PathBuf,
    home: PathBuf,
    cloud_dir: PathBuf,
}

impl Container {
    /// Runs `ignite` in the checkout: its exit code, standard output, and standard error.
    fn ignite(&self, args: &[&str]) -> (Option<i32>, String) {
        let (status, out, err) = self.ignite_split(args);
        (status, format!("{out}{err}"))
    }

    /// Standard output goes to a file, not a pipe: on Linux a cloud session refuses a long verb
    /// whose output is a pipe, as it would be under `| tail`, so a test that captured it through
    /// a pipe failed there while passing on macOS.
    fn ignite_split(&self, args: &[&str]) -> (Option<i32>, String, String) {
        let out_path = self.checkout.with_extension("stdout");
        let out_file = std::fs::File::create(&out_path).unwrap();
        let output = crate::bin::ignite_bin()
            .args(args)
            .current_dir(&self.checkout)
            .env("IGNITE_HOME", &self.home)
            .env("IGNITE_CLOUD_DIR", &self.cloud_dir)
            .env(CONTAINER_MARKER, "1")
            .stdout(out_file)
            .output()
            .unwrap();
        let stdout = std::fs::read(&out_path).unwrap_or_default();
        (
            output.status.code(),
            String::from_utf8_lossy(&stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    fn commit(&self, text: &str, subject: &str) {
        let path = self.checkout.join("crates/alpha/src/lib.rs");
        let mut contents = std::fs::read_to_string(&path).unwrap();
        contents.push_str(text);
        std::fs::write(&path, contents).unwrap();
        git(&self.checkout, &["commit", "-q", "-am", subject]);
    }
}

/// A session claims its ticket, checks and lands it through the daemon inside each command,
/// sends the records of its checks to the cloud listener, and never reaches the hub's private
/// API. `native`, which the cloud does not run, is left to tip verification, and the only ref
/// the session pushes is `staging`.
#[test]
fn a_cloud_session_starts_checks_and_lands_its_ticket() {
    let cloud = Cloud::new("land");
    let (id, code) = cloud.reserved("Alpha adds three numbers", SESSION);
    let session = cloud.container("box");

    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");
    let ticket = cloud.ticket(&id);
    assert_eq!(ticket["status"], "in_progress", "{ticket}");
    assert_eq!(ticket["assignee"], SESSION);
    assert_eq!(ticket["machine"], format!("cloud-{SESSION}"));

    session.commit(
        "\npub fn add3(a: u32, b: u32, c: u32) -> u32 {\n    add(add(a, b), c)\n}\n",
        "feat: add three numbers",
    );
    let (status, text) = session.ignite(&["check"]);
    assert_eq!(status, Some(0), "{text}");

    let (status, text, errors) =
        session.ignite_split(&["--json", "land", "-m", "Alpha adds three."]);
    assert_eq!(status, Some(0), "{text}{errors}");
    let landed: serde_json::Value = serde_json::from_str(text.trim())
        .unwrap_or_else(|_| panic!("land answers with JSON: {text}{errors}"));
    assert_eq!(
        landed["deferred_families"],
        serde_json::json!(["native"]),
        "{text}"
    );
    let subject = stdout(&git(
        &cloud.remote,
        &["log", "-1", "--format=%s", "staging"],
    ));
    assert_eq!(subject, "feat: add three numbers");
    let ticket = cloud.ticket(&id);
    assert_eq!(ticket["status"], "closed", "{ticket}");
    assert_eq!(ticket["landed"]["note"], "Alpha adds three.");

    // The hub has the records of the session's checks, under the session's machine.
    let hub_db = hub::open(&cloud.root.join("hub.db")).unwrap();
    let records: i64 = hub_db
        .query_row(
            "SELECT COUNT(*) FROM records WHERE machine = ?1 AND ticket = ?2",
            [format!("cloud-{SESSION}"), id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert!(records > 0, "the session sent no records");

    let pushes = cloud.pushes();
    assert!(!pushes.is_empty(), "the landing pushed staging");
    // The session pushed only `staging`. The check before the landing sent the committed work
    // to the hub, whose machine pushed it to the ticket's saved-work ref.
    let saved = format!("refs/ignite/tickets/{id}");
    for (name, new, by_session) in &pushes {
        let expected = if *by_session {
            "refs/heads/staging"
        } else {
            saved.as_str()
        };
        assert_eq!(name, expected, "{pushes:?}");
        assert!(!new.chars().all(|c| c == '0'), "a deletion: {pushes:?}");
    }
    assert!(
        pushes.iter().any(|(_, _, by_session)| *by_session),
        "{pushes:?}"
    );
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

/// A session reads the fleet's result cache and check history through the cloud listener, and
/// stores its own results only in the container: the hub's cache gains nothing from it, and a
/// pass the fleet recorded on the same inputs saves a second session the run.
#[test]
fn a_cloud_session_finds_the_fleets_results_and_stores_none_of_its_own() {
    let cloud = Cloud::new("results");
    let added = "\npub fn add4(a: u32, b: u32, c: u32, d: u32) -> u32 {\n    a + b + c + d\n}\n";
    let (first, code) = cloud.reserved("Alpha adds four numbers", SESSION);
    let session = cloud.container("first");
    let listener = cloud.listener();
    let start = |container: &Container, id: &TicketId, code: &str| {
        let args = [
            "start",
            id.as_str(),
            "--cloud-code",
            code,
            "--cloud-hub",
            &listener,
        ];
        let (status, text) = container.ignite(&args);
        assert_eq!(status, Some(0), "{text}");
    };
    start(&session, &first, &code);
    session.commit(added, "feat: add four numbers");
    let (status, text) = session.ignite(&["check"]);
    assert_eq!(status, Some(0), "{text}");
    assert!(!text.contains("no check history"), "{text}");

    let hub_db = hub::open(&cloud.root.join("hub.db")).unwrap();
    let count = |sql: &str| {
        hub_db
            .query_row(sql, [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(
        count("SELECT COUNT(*) FROM results"),
        0,
        "the session stored a result"
    );

    // A fleet machine records a pass on the same inputs.
    let local = ignite_store::local::open(&session.home.join("daemon.db")).unwrap();
    let mut keys = local
        .prepare("SELECT check_name, hash, platform FROM results")
        .unwrap();
    let keys: Vec<(String, String, String)> = keys
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(!keys.is_empty(), "the session kept its results locally");
    for (check, hash, platform) in &keys {
        hub_db
            .execute(
                "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at,
                   last_lookup, output)
                 VALUES (?1, ?2, ?3, 'pass', 'm-1', 1, '2026-01-01T00:00:00Z',
                   '2026-01-01T00:00:00Z', NULL)",
                [check, hash, platform],
            )
            .unwrap();
    }

    // A second session making the same change, with nothing in its own container's cache,
    // takes the fleet's pass instead of running the check.
    let (second, code) = cloud.reserved("Alpha adds four numbers again", OTHER_SESSION);
    let again = cloud.container("second");
    start(&again, &second, &code);
    again.commit(added, "feat: add four numbers");
    let (status, text) = again.ignite(&["check"]);
    assert_eq!(status, Some(0), "{text}");
    assert!(text.contains("1 from cache, 0 run"), "{text}");
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

/// A session that gives its ticket back sends its work as a bundle, which the hub's machine
/// pushes to the ticket's saved-work ref; the session itself pushes and deletes nothing.
#[test]
fn a_cloud_session_releases_its_ticket_with_its_work_saved_by_the_hub() {
    let cloud = Cloud::new("release");
    let (id, code) = cloud.reserved("Alpha learns to double", OTHER_SESSION);
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");
    session.commit(
        "\npub fn double(a: u32) -> u32 {\n    a * 2\n}\n",
        "feat: double",
    );
    std::fs::write(session.checkout.join("notes.txt"), "half done\n").unwrap();

    let (status, text) = session.ignite(&["release", "-m", "Blocked on the rules."]);
    assert_eq!(status, Some(0), "{text}");
    let ticket = cloud.ticket(&id);
    assert_eq!(ticket["status"], "open", "{ticket}");
    let saved = format!("refs/ignite/tickets/{id}");
    assert_eq!(
        ticket["metadata"]["saved_branch"],
        saved.as_str(),
        "{ticket}"
    );
    // The saved commit holds the committed work and the uncommitted file.
    let files = stdout(&git(
        &cloud.remote,
        &["show", "--name-only", "--format=", &saved],
    ));
    assert!(files.contains("notes.txt"), "{files}");
    let parent = cloud.remote_rev(&format!("{saved}~1"));
    assert_eq!(
        parent,
        stdout(&git(&session.checkout, &["rev-parse", "HEAD"]))
    );

    let pushes = cloud.pushes();
    assert_eq!(pushes.len(), 1, "{pushes:?}");
    let (name, _, by_session) = &pushes[0];
    assert_eq!(name, &saved);
    assert!(
        !by_session,
        "the hub's machine pushed the saved work: {pushes:?}"
    );
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

/// A session whose ticket has nothing to land, such as an audit that passed, ends it with
/// `ignite close` as a fleet worker does, through the cloud listener only.
#[test]
fn a_cloud_session_closes_a_ticket_with_nothing_to_land() {
    let cloud = Cloud::new("close");
    let (id, code) = cloud.reserved("Audit the milestone", OTHER_SESSION);
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");

    let (status, text) = session.ignite(&["close", "-m", "The audit passed."]);
    assert_eq!(status, Some(0), "{text}");
    let ticket = cloud.ticket(&id);
    assert_eq!(ticket["status"], "closed", "{ticket}");
    assert!(ticket.to_string().contains("The audit passed."), "{ticket}");
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

/// A session that never releases, as one that stalls or is frozen, still leaves its committed
/// work in the ticket's saved-work ref: each `ignite check` sends the committed work to the
/// hub, once for each distinct `HEAD`, and leaves uncommitted edits in the container.
#[test]
fn a_cloud_session_that_never_releases_leaves_its_committed_work_saved() {
    let cloud = Cloud::new("dropped");
    let (id, code) = cloud.reserved("Alpha learns to square", OTHER_SESSION);
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");
    session.commit(
        "\npub fn square(a: u32) -> u32 {\n    a * a\n}\n",
        "feat: square",
    );
    std::fs::write(session.checkout.join("notes.txt"), "half done\n").unwrap();

    let (status, text) = session.ignite(&["check"]);
    assert_eq!(status, Some(0), "{text}");
    let saved = format!("refs/ignite/tickets/{id}");
    let head = stdout(&git(&session.checkout, &["rev-parse", "HEAD"]));
    assert_eq!(
        cloud.remote_rev(&saved),
        head,
        "the saved ref holds the commit"
    );
    let pushes = cloud.pushes();
    assert_eq!(pushes.len(), 1, "{pushes:?}");
    assert_eq!((&pushes[0].0, pushes[0].2), (&saved, false), "{pushes:?}");

    // The same HEAD is not sent again.
    let (status, text) = session.ignite(&["check"]);
    assert_eq!(status, Some(0), "{text}");
    assert_eq!(cloud.pushes().len(), 1, "{:?}", cloud.pushes());
    // The session is dropped here without a release; the ticket is still held, and the work
    // the next worker resumes from is in the saved ref.
    assert_eq!(cloud.ticket(&id)["status"], "in_progress");
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

/// A bundle whose push the hub cannot confirm is sent once. The release stops and names the
/// saved ref to check, the ticket stays held and the work stays in the checkout, so releasing
/// again once the remote accepts pushes saves it.
#[test]
fn a_release_whose_save_the_hub_cannot_confirm_keeps_the_ticket_and_its_work() {
    let cloud = Cloud::new("unconfirmed");
    let (id, code) = cloud.reserved("Alpha learns to halve", OTHER_SESSION);
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");
    std::fs::write(session.checkout.join("notes.txt"), "half done\n").unwrap();

    // The remote declines the hub's push, which the hub answers with a server error.
    let hook = cloud.remote.join("hooks").join("update");
    let accepting = std::fs::read_to_string(&hook).unwrap();
    std::fs::write(
        &hook,
        accepting.replace("#!/bin/sh\n", "#!/bin/sh\ntrap 'exit 1' EXIT\n"),
    )
    .unwrap();
    let (status, text) = session.ignite(&["release", "-m", "Blocked on the rules."]);
    assert_ne!(status, Some(0), "{text}");
    assert!(text.contains("did not confirm"), "{text}");
    let saved = format!("refs/ignite/tickets/{id}");
    assert!(
        text.contains(&format!("ls-remote <remote> {saved}")),
        "{text}"
    );
    assert_eq!(cloud.pushes().len(), 1, "the bundle was sent once");
    assert_eq!(cloud.ticket(&id)["status"], "in_progress");
    assert!(session.checkout.join("notes.txt").exists());

    std::fs::write(&hook, accepting).unwrap();
    let (status, text) = session.ignite(&["release", "-m", "Blocked on the rules."]);
    assert_eq!(status, Some(0), "{text}");
    let ticket = cloud.ticket(&id);
    assert_eq!(ticket["status"], "open", "{ticket}");
    let files = stdout(&git(
        &cloud.remote,
        &["show", "--name-only", "--format=", &saved],
    ));
    assert!(files.contains("notes.txt"), "{files}");
}

/// The repository's `Stop` hook calls `turn-ended` with the container's session. A turn that
/// ends holding the ticket with nothing running is kept going once, and ending it again gives
/// the ticket back with its work saved and the worker's last message as the note.
#[test]
fn a_cloud_sessions_turn_end_is_blocked_once_then_releases_with_the_note() {
    let cloud = Cloud::new("turn");
    let (id, code) = cloud.reserved("Alpha learns to triple", SESSION);
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");

    let (status, text) = session.ignite(&["turn-ended", "--session", OTHER_SESSION]);
    assert_eq!(status, Some(0), "{text}");
    assert!(
        text.starts_with("pass"),
        "another session is let go: {text}"
    );

    let (status, text) = session.ignite(&["turn-ended", "--session", SESSION]);
    assert_eq!(status, Some(0), "{text}");
    assert!(text.starts_with("block"), "{text}");
    assert!(text.contains(id.as_str()), "{text}");
    assert_eq!(cloud.ticket(&id)["status"], "in_progress");

    let (status, text) = session.ignite(&[
        "turn-ended",
        "--session",
        SESSION,
        "--again",
        "--note",
        "Stuck on the tripling rule.",
    ]);
    assert_eq!(status, Some(0), "{text}");
    assert!(text.starts_with("released"), "{text}");
    let ticket = cloud.ticket(&id);
    assert_eq!(ticket["status"], "open", "{ticket}");
    let notes = ticket.to_string();
    assert!(notes.contains("Stuck on the tripling rule."), "{ticket}");
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

/// A session tells the holder of another ticket and files a ticket with the same commands a
/// fleet worker uses, and reaches only the cloud listener.
#[test]
fn a_cloud_session_tells_another_tickets_holder_and_files_a_ticket() {
    let cloud = Cloud::new("tell");
    let (id, code) = cloud.reserved("Alpha learns to halve", SESSION);
    let (held, _) = cloud.reserved("Alpha learns to triple", OTHER_SESSION);
    let holder = "cli-claude-0a1b2c3d";
    hub::open(&cloud.root.join("hub.db"))
        .unwrap()
        .execute(
            "UPDATE tickets SET status = 'in_progress', assignee = ?1, session = ?1
             WHERE id = ?2",
            [holder, held.as_str()],
        )
        .unwrap();
    let session = cloud.container("box");
    let (status, text) = session.ignite(&[
        "start",
        id.as_str(),
        "--cloud-code",
        &code,
        "--cloud-hub",
        &cloud.listener(),
    ]);
    assert_eq!(status, Some(0), "{text}");

    let (status, text) = session.ignite(&["tell", held.as_str(), "Halving lands first."]);
    assert_eq!(status, Some(0), "{text}");
    assert!(
        text.contains(&format!("told     {held} and its session {holder}")),
        "{text}"
    );
    let ticket = cloud.ticket(&held);
    let comment = &ticket["comments"][0];
    assert_eq!(
        comment["text"],
        format!("from {SESSION}: Halving lands first.")
    );
    assert_eq!(ticket["metadata"]["tell"], comment["n"], "{ticket}");

    let (status, text, errors) = session.ignite_split(&[
        "--json",
        "ticket",
        "create",
        "Alpha overflows on large inputs",
    ]);
    assert_eq!(status, Some(0), "{text}{errors}");
    let created: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
    let filed = TicketId::new(created["results"][0]["id"].as_str().unwrap()).unwrap();
    let ticket = cloud.ticket(&filed);
    assert_eq!(
        ticket["title"], "Alpha overflows on large inputs",
        "{ticket}"
    );
    assert_eq!(cloud.private_calls.load(Ordering::SeqCst), 0);
}

fn clone(root: &Path, remote: &Path, name: &str) -> PathBuf {
    git(
        root,
        &[
            "clone",
            "-q",
            "-b",
            "staging",
            remote.to_str().unwrap(),
            name,
        ],
    );
    let path = root.join(name);
    identify(&path);
    git(&path, &["branch", "-q", "master", "origin/master"]);
    path
}

fn git(dir: &Path, args: &[&str]) -> Output {
    run(dir, "git", args)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn run(dir: &Path, program: &str, args: &[&str]) -> Output {
    let out = Command::new(program)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{program} {args:?} in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn identify(repo: &Path) {
    git(repo, &["config", "user.name", "Ignite Test"]);
    git(repo, &["config", "user.email", "test@example.invalid"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

fn write_repository(dir: &Path, url: &str) {
    let (path, command, script) = crate::fixture::adapter("core-checks");
    let files: &[(&str, String)] = &[
        ("ignite.toml", config(url)),
        (".gitignore", ".trees/\ntarget/\n".to_owned()),
        (
            "Cargo.toml",
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/alpha\"]\n".to_owned(),
        ),
        (
            "crates/alpha/Cargo.toml",
            "[package]\nname = \"alpha\"\nversion = \"0.1.0\"\nedition = \"2021\"\n".to_owned(),
        ),
        (
            "crates/alpha/src/lib.rs",
            "pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n".to_owned(),
        ),
        (
            "checks/families.toml",
            MANIFEST.replace("{adapter}", command),
        ),
        (path, script),
    ];
    for (relative, text) in files {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}
