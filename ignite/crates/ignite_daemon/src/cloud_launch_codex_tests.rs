//! The cloud launcher's native Codex Cloud driver: a real [`CloudLauncher`] over the fake hub of
//! `cloud_launch_tests.rs` and a fake native client, and [`ProgramCodex`] against a scripted
//! adapter (this test binary run again).

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;

use ignite_core::config::{CODEX_CLIENT_VERSION, CODEX_PROTOCOL, Config, Os};
use ignite_core::fakes::FakeClock;
use ignite_core::ids::{CloudSessionId, MachineId, SessionId, TicketId};
use ignite_core::protocol::cloud::{CloudProvider, OpenCloudSession};
use ignite_core::protocol::hub::{NextReply, Reservation};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Result};

use super::tests::{CODE, CONFIG, FakeCloudHub, START, TICKET};
use super::*;

const THREAD: &str = "0199a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
const ENVIRONMENT: &str = "asenvcfg_saved";
const MODEL: &str = "codex-selected-model";

/// How the fake client answers one submission.
#[derive(Clone, Copy, Debug)]
enum Submit {
    Admit,
    /// Admits the message, then loses the reply.
    LoseReplyAfterAdmission,
    /// Fails before admission, with the outcome unknown to the caller.
    FailUnknown,
    Reject,
}

/// The native Codex Cloud client: one thread, whose admitted messages are its turns.
#[derive(Default)]
struct FakeCodex {
    prewarm_fails: Mutex<bool>,
    prewarms: Mutex<Vec<(String, String)>>,
    submits: Mutex<VecDeque<Submit>>,
    /// Every submission tried, as (thread, message ID, text).
    tried: Mutex<Vec<(String, String, String)>>,
    /// The message IDs admitted, each once: the service deduplicates by message ID.
    admitted: Mutex<Vec<String>>,
    status_fails: Mutex<bool>,
    turn: Mutex<Option<CodexTurn>>,
}

impl CodexCloud for FakeCodex {
    fn prewarm(&self, environment: &str, model: &str) -> Result<CloudSessionId> {
        lock(&self.prewarms).push((environment.to_owned(), model.to_owned()));
        if *lock(&self.prewarm_fails) {
            return Err(Error::Io("the prewarm timed out".to_owned()));
        }
        Ok(CloudSessionId::new(THREAD).unwrap())
    }

    fn submit(
        &self,
        thread: &CloudSessionId,
        message: &str,
        text: &str,
    ) -> std::result::Result<(), SubmitError> {
        lock(&self.tried).push((thread.to_string(), message.to_owned(), text.to_owned()));
        let admit = |admitted: &Mutex<Vec<String>>| {
            let mut admitted = lock(admitted);
            if !admitted.iter().any(|m| m == message) {
                admitted.push(message.to_owned());
            }
        };
        match lock(&self.submits).pop_front().unwrap_or(Submit::Admit) {
            Submit::Admit => {
                admit(&self.admitted);
                Ok(())
            }
            Submit::LoseReplyAfterAdmission => {
                admit(&self.admitted);
                Err(SubmitError::Unknown("the connection closed".to_owned()))
            }
            Submit::FailUnknown => Err(SubmitError::Unknown("the request timed out".to_owned())),
            Submit::Reject => Err(SubmitError::Rejected("the message is too large".to_owned())),
        }
    }

    fn status(&self, _thread: &CloudSessionId, message: Option<&str>) -> Result<CodexStatus> {
        if *lock(&self.status_fails) {
            return Err(Error::Io("the status call failed".to_owned()));
        }
        Ok(CodexStatus {
            admitted: message.map(|m| lock(&self.admitted).iter().any(|a| a == m)),
            turn: lock(&self.turn)
                .clone()
                .unwrap_or(CodexTurn::Running { started_at: None }),
        })
    }
}

/// The launcher does not run `claude` for a Codex launch.
struct NoCli;

impl CloudCli for NoCli {
    fn turn(&self, _: &TicketId, command: &[String]) -> Result<String> {
        panic!("a Codex launch ran a turn: {command:?}")
    }
    fn send(&self, command: &[String], _: &str) -> Result<()> {
        panic!("a Codex launch sent with claude: {command:?}")
    }
}

struct Rig {
    dir: PathBuf,
    hub: Arc<FakeCloudHub>,
    codex: Arc<FakeCodex>,
    clock: Arc<FakeClock>,
    launcher: CloudLauncher,
}

fn config() -> Config {
    let codex = format!(
        "[pool.cloud.codex]\nenvironment = \"{ENVIRONMENT}\"\nprogram = \"adapter\"\n\
         client = \"{CODEX_CLIENT_VERSION}\"\n\
         worker_env = \"/workspace/tools/env.sh\"\n\
         worker_setup = \"Prepare a writable checkout with the project setup script.\"\n\
         [pool.models.codex]\nlight = \"codex-light-model\"\nselected = \"{MODEL}\"\n"
    );
    Config::parse("ignite.toml", &format!("{CONFIG}{codex}")).unwrap()
}

impl Rig {
    fn new(name: &str) -> Rig {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-cloud-codex-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Rig::over(dir, Arc::new(FakeCloudHub::default()), Some(Arc::default()))
    }

    /// A launcher over `dir` as its home, as after a restart when `dir` holds a state file.
    fn over(dir: PathBuf, hub: Arc<FakeCloudHub>, codex: Option<Arc<FakeCodex>>) -> Rig {
        let clock = Arc::new(FakeClock::new(Timestamp::from_millis(START)));
        let launcher = CloudLauncher::new(
            &config(),
            "launcher",
            LauncherParts {
                machine: MachineId::new("m-1").unwrap(),
                os: Os::Macos,
                hub: hub.clone(),
                cli: Arc::new(NoCli),
                codex: codex.clone().map(|codex| codex as Arc<dyn CodexCloud>),
                clock: clock.clone(),
                costs: Box::new(|_: &TicketId, _: &ignite_core::cli::TurnEvents| {}),
                home: dir.clone(),
            },
        )
        .unwrap();
        Rig {
            dir,
            hub,
            codex: codex.unwrap_or_default(),
            clock,
            launcher,
        }
    }

    /// The same home, hub and client, as a daemon started again.
    fn restarted(self) -> Rig {
        Rig::over(self.dir, self.hub, Some(self.codex))
    }

    fn reserve(&self) {
        let detail = serde_json::from_value(json!({
            "id": TICKET, "parent": "T", "next_child": 1, "title": "Card work",
            "body": "", "type": "task", "status": "open", "priority": 2,
            "assignee": null, "labels": [], "defer_until": null, "close_reason": null,
            "created_at": "2027-01-01T00:00:00.000Z", "created_by": "test",
            "updated_at": "2027-01-01T00:00:00.000Z", "closed_at": null, "version": 1,
            "session": null, "edges": [], "children": [], "ready": true, "blocked_by": [],
            "model_labels": {"tier": "selected"},
        }))
        .unwrap();
        lock(&self.hub.tickets).insert(TicketId::new(TICKET).unwrap(), detail);
        lock(&self.hub.next).push(NextReply::Reserved(Reservation {
            ticket: TicketId::new(TICKET).unwrap(),
            machine: MachineId::new("cloud").unwrap(),
            session: SessionId::new("reservation-1").unwrap(),
            expires_at: Timestamp::from_millis(START).plus_seconds(1800.0),
            code: "reservation-code".to_owned(),
            provider: Some("codex".to_owned()),
            master_blocker: false,
        }));
    }

    fn submits(&self, script: &[Submit]) {
        lock(&self.codex.submits).extend(script.iter().copied());
    }

    fn tried(&self) -> Vec<(String, String, String)> {
        lock(&self.codex.tried).clone()
    }

    fn released(&self) -> Vec<CloudSessionRelease> {
        lock(&self.hub.released).clone()
    }

    fn state(&self) -> String {
        fs::read_to_string(self.dir.join(STATE_FILE)).unwrap_or_default()
    }

    /// The hub counts the ticket as open, claimed by the thread.
    fn open(&self) {
        lock(&self.hub.status).sessions = vec![OpenCloudSession {
            ticket: TicketId::new(TICKET).unwrap(),
            provider: CloudProvider::Codex,
            session: Some(THREAD.to_owned()),
            since: Timestamp::from_millis(START).plus_seconds(30.0),
            last_post: Some(Timestamp::from_millis(START).plus_seconds(60.0)),
        }];
    }
}

fn thread() -> CloudSessionId {
    CloudSessionId::new(THREAD).unwrap()
}

#[test]
fn a_codex_launch_prewarms_in_the_saved_environment_registers_and_submits_once() {
    let rig = Rig::new("launch");
    rig.reserve();
    rig.launcher.round().unwrap();

    let ask = lock(&rig.hub.asks)[0].clone();
    let offered: Vec<String> = ask
        .room
        .unwrap()
        .providers
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(offered, ["claude", "codex"]);
    assert_eq!(
        *lock(&rig.codex.prewarms),
        [(ENVIRONMENT.to_owned(), MODEL.to_owned())]
    );
    let launch = lock(&rig.hub.launches)[0].clone();
    assert_eq!(launch.provider, CloudProvider::Codex);
    assert_eq!(launch.session, Some(thread()));
    let registered = lock(&rig.hub.registered).clone();
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0].session, thread());
    assert_eq!(registered[0].routine, ENVIRONMENT);

    let tried = rig.tried();
    assert_eq!(tried.len(), 1, "one submission");
    assert_eq!(tried[0].0, THREAD);
    assert!(
        tried[0]
            .2
            .contains("source '/workspace/tools/env.sh' && ignite start")
    );
    assert!(
        tried[0].2.contains(&format!("--cloud-code {CODE}")),
        "{}",
        tried[0].2
    );
    assert!(
        tried[0]
            .2
            .contains("Prepare a writable checkout with the project setup script.")
    );
    assert!(rig.released().is_empty());
    let followed = rig.launcher.followed();
    assert_eq!(followed.len(), 1);
    assert_eq!(followed[0].session, thread());
    let state = rig.state();
    assert!(state.contains(THREAD) && !state.contains(CODE), "{state}");
    assert!(!state.contains("pending"), "{state}");
}

#[test]
fn a_failed_prewarm_mints_no_code_and_gives_the_ticket_back() {
    let rig = Rig::new("prewarm");
    *lock(&rig.codex.prewarm_fails) = true;
    rig.reserve();
    rig.launcher.round().unwrap();
    assert!(lock(&rig.hub.launches).is_empty(), "no code was asked for");
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].session, None);
    assert!(
        released[0].reason.contains("prewarm"),
        "{}",
        released[0].reason
    );
    assert!(rig.tried().is_empty());
    assert!(lock(&rig.hub.registered).is_empty());
}

#[test]
fn a_reply_lost_after_admission_is_reconciled_without_another_turn() {
    let rig = Rig::new("lost");
    rig.submits(&[Submit::LoseReplyAfterAdmission]);
    rig.reserve();
    rig.launcher.round().unwrap();
    assert_eq!(
        rig.tried().len(),
        1,
        "the admitted prompt is not submitted again"
    );
    assert_eq!(lock(&rig.codex.admitted).len(), 1);
    assert!(rig.released().is_empty());
    assert_eq!(rig.launcher.followed().len(), 1);
}

/// A submission the status says was not admitted is retried once under the same message ID; a
/// second failure, or a rejection, gives the ticket back.
#[test]
fn an_unadmitted_prompt_is_retried_once_under_its_message_id() {
    let rig = Rig::new("retry");
    rig.submits(&[Submit::FailUnknown, Submit::Admit]);
    rig.reserve();
    rig.launcher.round().unwrap();
    let tried = rig.tried();
    assert_eq!(tried.len(), 2);
    assert_eq!(tried[0].1, tried[1].1, "the retry keeps the message ID");
    assert_eq!(rig.launcher.followed().len(), 1);

    for (name, script) in [
        ("twice", vec![Submit::FailUnknown, Submit::FailUnknown]),
        ("rejected", vec![Submit::Reject]),
    ] {
        let rig = Rig::new(name);
        rig.submits(&script);
        rig.reserve();
        rig.launcher.round().unwrap();
        assert_eq!(rig.tried().len(), script.len(), "{name}");
        let released = rig.released();
        assert_eq!(released.len(), 1, "{name}");
        assert_eq!(released[0].session, Some(thread()));
        assert!(!released[0].reason.contains(CODE), "{}", released[0].reason);
        assert!(rig.launcher.followed().is_empty());
        assert!(!rig.state().contains("pending"), "{}", rig.state());
    }
}

/// A submission whose outcome cannot be reconciled stays pending in the state file, and a
/// restarted launcher finishes it from the status alone, without sending it again.
#[test]
fn an_ambiguous_submission_is_recovered_after_a_restart_without_another_turn() {
    let rig = Rig::new("ambiguous");
    rig.submits(&[Submit::LoseReplyAfterAdmission]);
    *lock(&rig.codex.status_fails) = true;
    rig.reserve();
    rig.launcher.round().unwrap();
    assert!(rig.released().is_empty());
    assert!(rig.launcher.followed().is_empty());
    let state = rig.state();
    assert!(
        state.contains("pending") && !state.contains(CODE),
        "{state}"
    );

    *lock(&rig.codex.status_fails) = false;
    let rig = rig.restarted();
    rig.open();
    rig.clock.advance(15.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.tried().len(), 1, "no second turn");
    assert!(rig.released().is_empty());
    assert_eq!(rig.launcher.followed()[0].session, thread());
    assert!(!rig.state().contains("pending"), "{}", rig.state());
}

/// A launch that stopped before its prompt was submitted, or whose prompt was never admitted,
/// is given back by the restarted launcher, since the code is not kept to send it.
#[test]
fn an_interrupted_launch_is_given_back_after_a_restart() {
    let expires = Timestamp::from_millis(START).plus_seconds(900.0);
    for (name, message) in [("before", None), ("unadmitted", Some("m-1"))] {
        let rig = Rig::new(name);
        let pending = PendingCodex {
            ticket: TicketId::new(TICKET).unwrap(),
            thread: thread(),
            code_expires_at: expires,
            message: message.map(str::to_owned),
        };
        let state = json!({"sessions": [], "pending": [pending]});
        fs::write(rig.dir.join(STATE_FILE), state.to_string()).unwrap();
        let rig = rig.restarted();
        rig.launcher.round().unwrap();
        let released = rig.released();
        assert_eq!(released.len(), 1, "{name}");
        assert_eq!(released[0].session, Some(thread()));
        assert!(
            released[0].reason.contains("code is not kept"),
            "{}",
            released[0].reason
        );
        assert!(rig.tried().is_empty());
        assert!(!rig.state().contains("pending"), "{}", rig.state());
    }
}

#[test]
fn a_failed_turn_gives_the_ticket_back_naming_the_thread() {
    let rig = Rig::new("failed");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    rig.clock.advance(120.0);
    rig.launcher.round().unwrap();
    assert!(rig.released().is_empty(), "a running turn is followed");
    *lock(&rig.codex.turn) = Some(CodexTurn::Failed {
        reason: "the environment failed to start".to_owned(),
    });
    rig.clock.advance(15.0);
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].session, Some(thread()));
    let reason = &released[0].reason;
    assert!(
        reason.contains(THREAD) && reason.contains(TICKET),
        "{reason}"
    );
    assert!(reason.contains("failed to start"), "{reason}");
    assert!(rig.launcher.followed().is_empty());
}

#[test]
fn a_completed_unclaimed_turn_only_releases_its_reservation() {
    let rig = Rig::new("completed-before-claim");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    *lock(&rig.codex.turn) = Some(CodexTurn::Completed { summary: None });
    rig.launcher.round().unwrap();
    assert!(
        rig.released().is_empty(),
        "a claimed ticket stays with the worker"
    );

    lock(&rig.hub.status).sessions[0].session = None;
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert!(released[0].reservation_only);
    assert_eq!(released[0].session, Some(thread()));
    assert!(released[0].reason.contains("before claiming"));
    assert!(rig.launcher.followed().is_empty());
}

fn at(seconds: f64) -> Timestamp {
    Timestamp::from_millis(START).plus_seconds(seconds)
}

/// The turn that runs the ticket prompt, as the native client reports it: running since
/// `seconds` after the launch.
fn running_since(seconds: f64) -> CodexTurn {
    CodexTurn::Running {
        started_at: Some(at(seconds)),
    }
}

/// A claimed thread whose shell waits on an attached command posts no transcript. While the
/// native client reports its turn running, it outlives the 30 minutes of silence that wake a
/// Claude session, however often the status is read, until two hours after the turn's
/// provider-reported start. Then the silence rules apply: one wake message, and the ticket back
/// 30 minutes later.
#[test]
fn a_running_turn_holds_its_claim_for_two_hours_from_its_start() {
    let rig = Rig::new("running");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    *lock(&rig.codex.turn) = Some(running_since(5.0));
    // Rounds every 15 minutes read the status again and again.
    while rig.clock.now() < at(5.0 + 7200.0 - 900.0) {
        rig.clock.advance(900.0);
        rig.launcher.round().unwrap();
    }
    assert_eq!(rig.tried().len(), 1, "no wake message within the window");
    assert!(rig.released().is_empty(), "the claim is kept");
    rig.clock.set(at(5.0 + 7200.0));
    rig.launcher.round().unwrap();
    let tried = rig.tried();
    assert_eq!(tried.len(), 2, "the wake message at the window's end");
    assert!(tried[1].2.contains("attached command"), "{}", tried[1].2);
    rig.clock.advance(1800.0);
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1, "taken back 30 minutes after the wake");
    assert!(
        released[0].reason.contains("wake"),
        "{}",
        released[0].reason
    );
}

/// Without a running turn whose start the launcher can trust, a claimed thread is woken after
/// 30 minutes of silence, as a Claude session is: an idle or completed turn, a running turn
/// that started over two hours ago or reports no start, and a status that cannot be read.
#[test]
fn a_thread_with_no_fresh_running_turn_follows_the_silence_rules() {
    let cases: [(&str, Option<CodexTurn>, bool); 5] = [
        ("idle", Some(CodexTurn::Idle), false),
        (
            "completed",
            Some(CodexTurn::Completed { summary: None }),
            false,
        ),
        ("stale", Some(running_since(-7200.0)), false),
        (
            "unstamped",
            Some(CodexTurn::Running { started_at: None }),
            false,
        ),
        ("unread", Some(running_since(5.0)), true),
    ];
    for (name, turn, status_fails) in cases {
        let rig = Rig::new(name);
        rig.reserve();
        rig.launcher.round().unwrap();
        rig.open();
        *lock(&rig.codex.turn) = turn;
        *lock(&rig.codex.status_fails) = status_fails;
        rig.clock.set(at(60.0 + 1799.0));
        rig.launcher.round().unwrap();
        assert_eq!(rig.tried().len(), 1, "{name}: not woken before 30 minutes");
        rig.clock.set(at(60.0 + 1800.0));
        rig.launcher.round().unwrap();
        assert_eq!(rig.tried().len(), 2, "{name}: woken after 30 minutes");
        rig.clock.advance(1800.0);
        rig.launcher.round().unwrap();
        assert_eq!(rig.released().len(), 1, "{name}: given back");
    }
}

/// A wake message whose outcome stays unknown counts as sent, so the next rounds do not give
/// the thread a second turn under a new message ID.
#[test]
fn an_unknown_wake_message_is_not_sent_again() {
    let rig = Rig::new("wake");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    rig.submits(&[Submit::LoseReplyAfterAdmission]);
    *lock(&rig.codex.status_fails) = true;
    rig.clock.advance(60.0 + 1800.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.tried().len(), 2, "the prompt, then the wake message");
    rig.clock.advance(15.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.tried().len(), 2, "the wake message is not sent again");
    assert!(rig.launcher.followed()[0].woken_at.is_some());
}

#[test]
fn a_codex_reservation_reaching_a_launcher_without_a_client_is_given_back() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-cloud-codex-none-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let rig = Rig::over(dir, Arc::new(FakeCloudHub::default()), None);
    rig.reserve();
    rig.launcher.round().unwrap();
    let ask = lock(&rig.hub.asks)[0].clone();
    assert_eq!(ask.room.unwrap().providers.len(), 1, "Codex is not offered");
    assert!(lock(&rig.hub.launches).is_empty());
    assert_eq!(rig.released().len(), 1);
}

const ROLE: &str = "cloud_launch::codex_tests::role_adapter";

/// Run by the tests as the adapter program: the arguments after `--` are the rig's directory and
/// then the operation. It records its arguments and standard input and prints the reply
/// scripted for its invocation.
#[test]
#[ignore = "run by the tests in this module as the Codex adapter"]
fn role_adapter() {
    let mut args = std::env::args().skip_while(|arg| arg != "--").skip(1);
    let Some(dir) = args.next().map(PathBuf::from) else {
        return;
    };
    let args: Vec<String> = args.collect();
    let n = fs::read_to_string(dir.join("count")).map_or(0, |t| t.trim().parse().unwrap()) + 1;
    fs::write(dir.join("count"), n.to_string()).unwrap();
    fs::write(dir.join(format!("args.{n}")), args.join("\0")).unwrap();
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input).unwrap();
    fs::write(dir.join(format!("stdin.{n}")), &input).unwrap();
    println!();
    print!(
        "{}",
        fs::read_to_string(dir.join(format!("reply.{n}"))).unwrap()
    );
    // Exit before libtest prints its summary after the reply.
    let _ = std::io::Write::flush(&mut std::io::stdout());
    std::process::exit(0);
}

/// [`ProgramCodex`] running the scripted adapter with the replies `replies`, one per call.
fn adapter(name: &str, replies: &[serde_json::Value]) -> (ProgramCodex, PathBuf) {
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-codex-adapter-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (n, reply) in replies.iter().enumerate() {
        fs::write(dir.join(format!("reply.{}", n + 1)), format!("{reply}\n")).unwrap();
    }
    let command = [
        std::env::current_exe().unwrap().display().to_string(),
        "--exact".to_owned(),
        ROLE.to_owned(),
        "--ignored".to_owned(),
        "--nocapture".to_owned(),
        "--".to_owned(),
        dir.display().to_string(),
    ];
    let program = ProgramCodex {
        command: command.to_vec(),
        cwd: dir.clone(),
    };
    (program, dir)
}

fn reply(fields: &serde_json::Value) -> serde_json::Value {
    let mut reply = json!({"protocol": CODEX_PROTOCOL, "client": CODEX_CLIENT_VERSION});
    reply
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    reply
}

/// The adapter's command line names only the operation; the prompt and its code go on standard
/// input with the protocol and client versions; replies are read by operation, an adapter on
/// another client is refused, and an error that echoes the prompt reaches no caller with the
/// code in it.
#[test]
fn the_adapter_gets_the_prompt_on_stdin_and_its_errors_are_scrubbed() {
    let prompt = format!("Run `ignite start T.1 --cloud-code {CODE} --cloud-hub https://h:1`");
    let replies = [
        reply(&json!({"thread": THREAD, "model": MODEL})),
        reply(&json!({})),
        reply(&json!({"admitted": true, "turn": {"state": "failed", "reason": "no executor"}})),
        reply(
            &json!({"ok": false, "error": format!("bad input: {prompt}"), "outcome": "rejected"}),
        ),
        reply(&json!({"ok": false, "error": format!("timeout sending {CODE}")})),
        json!({"protocol": CODEX_PROTOCOL, "client": "0.172.0"}),
    ];
    let (codex, dir) = adapter("calls", &replies);
    assert_eq!(codex.prewarm(ENVIRONMENT, MODEL).unwrap(), thread());
    codex.submit(&thread(), "message-1", &prompt).unwrap();
    let status = codex.status(&thread(), Some("message-1")).unwrap();
    assert_eq!(status.admitted, Some(true));
    assert_eq!(
        status.turn,
        CodexTurn::Failed {
            reason: "no executor".to_owned()
        }
    );
    let Err(SubmitError::Rejected(rejected)) = codex.submit(&thread(), "message-2", &prompt) else {
        panic!("not rejected");
    };
    let Err(SubmitError::Unknown(unknown)) = codex.submit(&thread(), "message-3", &prompt) else {
        panic!("not unknown");
    };
    for error in [&rejected, &unknown] {
        assert!(!error.contains(CODE), "{error}");
        assert!(error.contains("[redacted]"), "{error}");
    }
    let Err(SubmitError::Unknown(other)) = codex.submit(&thread(), "message-4", &prompt) else {
        panic!("another client's reply was trusted");
    };
    assert!(other.contains("0.172.0"), "{other}");

    let read = |kind: &str, n: u32| fs::read_to_string(dir.join(format!("{kind}.{n}"))).unwrap();
    let operations: Vec<String> = (1..=6).map(|n| read("args", n)).collect();
    assert_eq!(
        operations,
        ["prewarm", "submit", "status", "submit", "submit", "submit"]
    );
    let prewarm: serde_json::Value = serde_json::from_str(&read("stdin", 1)).unwrap();
    assert_eq!(prewarm["environment"], ENVIRONMENT);
    assert_eq!(prewarm["model"], MODEL);
    assert_eq!(prewarm["client"], CODEX_CLIENT_VERSION);
    let submit: serde_json::Value = serde_json::from_str(&read("stdin", 2)).unwrap();
    assert_eq!(submit["protocol"], CODEX_PROTOCOL);
    assert_eq!(
        (&submit["thread"], &submit["message"], &submit["text"]),
        (&json!(THREAD), &json!("message-1"), &json!(prompt))
    );
}

/// The adapter's status names the running turn's start in Unix seconds, beside timing fields the
/// launcher ignores. An adapter that reports no start still parses, as a running turn with none.
#[test]
fn the_adapter_reports_when_a_running_turn_started() {
    let start_s = START / 1000;
    let replies = [
        reply(&json!({"turn": {
            "state": "running", "id": "turn-1", "started_at_s": start_s,
            "completed_at_s": null, "duration_ms": null,
        }})),
        reply(&json!({"turn": {"state": "running"}})),
        reply(&json!({"turn": {
            "state": "completed", "id": "turn-1", "started_at_s": start_s,
            "completed_at_s": start_s + 5, "duration_ms": 5000,
        }})),
    ];
    let (codex, _dir) = adapter("turn-start", &replies);
    let turn = |codex: &ProgramCodex| codex.status(&thread(), None).unwrap().turn;
    assert_eq!(
        turn(&codex),
        CodexTurn::Running {
            started_at: Some(Timestamp::from_millis(START))
        }
    );
    assert_eq!(turn(&codex), CodexTurn::Running { started_at: None });
    assert_eq!(turn(&codex), CodexTurn::Completed { summary: None });
}

#[test]
fn the_adapter_reports_an_optional_summary_on_completed_turns() {
    let replies = [
        reply(&json!({"turn": {"state": "completed"}})),
        reply(&json!({"turn": {
            "state": "completed",
            "summary": "setup failed: missing ignite binary",
        }})),
    ];
    let (codex, _dir) = adapter("completed-summary", &replies);
    let turn = |codex: &ProgramCodex| codex.status(&thread(), None).unwrap().turn;
    assert_eq!(turn(&codex), CodexTurn::Completed { summary: None });
    assert_eq!(
        turn(&codex),
        CodexTurn::Completed {
            summary: Some("setup failed: missing ignite binary".to_owned())
        }
    );
}

#[test]
fn a_completed_unclaimed_turn_includes_a_bounded_summary_in_the_release_reason() {
    let rig = Rig::new("completed-summary-before-claim");
    rig.reserve();
    rig.launcher.round().unwrap();
    rig.open();
    lock(&rig.hub.status).sessions[0].session = None;
    *lock(&rig.codex.turn) = Some(CodexTurn::Completed {
        summary: Some("  setup failed: missing ignite binary  ".to_owned()),
    });
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert!(released[0].reservation_only);
    assert_eq!(
        released[0].reason,
        format!(
            "the Codex thread {THREAD} finished its turn before claiming {TICKET}: \
             setup failed: missing ignite binary"
        )
    );

    let long_summary = "a".repeat(600);
    let bounded = completed_before_claim_reason(
        &thread(),
        &TicketId::new(TICKET).unwrap(),
        Some(&long_summary),
    );
    assert_eq!(
        bounded,
        format!(
            "the Codex thread {THREAD} finished its turn before claiming {TICKET}: {}...",
            "a".repeat(500)
        )
    );

    let blank =
        completed_before_claim_reason(&thread(), &TicketId::new(TICKET).unwrap(), Some("  \n\t "));
    assert_eq!(
        blank,
        format!("the Codex thread {THREAD} finished its turn before claiming {TICKET}")
    );
}
