//! The cloud launcher end to end: a real [`CloudLauncher`] whose turns run under a real
//! `SupervisedLauncher` and whose messages go to a real child process, both of which are a
//! scripted `claude` (this test binary run again), over a fake hub and a fake clock.
//!
//! The scripted `claude` records each invocation's arguments, and its standard input when it
//! is sending to a cloud session, in the rig's directory, then prints the output and exits with
//! the status scripted for that invocation. A launch turn's output is the fixture captured from
//! a real launch turn.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::json;

use ignite_core::cli::TurnEvents;
use ignite_core::cli::cloud::{MESSAGE_PREFIX, message_text, wake_text};
use ignite_core::config::{Config, Os};
use ignite_core::fakes::FakeClock;
use ignite_core::ids::{CloudSessionId, MachineId, SessionId, TicketId};
use ignite_core::protocol::cloud::{
    CloudLaunch, CloudLaunchRequest, CloudRoutine, CloudSessionRegister, CloudSessionRegistered,
    CloudSessionRelease, CloudSessionReleased, CloudStatus, OpenCloudSession,
};
use ignite_core::protocol::hub::{MachineFree, NextReply, Reservation};
use ignite_core::protocol::tell::told_text;
use ignite_core::protocol::tickets::TicketDetail;
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Result};

use super::*;
use crate::supervise::SupervisedLauncher;

const ROLES: &str = "cloud_launch::tests::";
pub(super) const START: i64 = 1_800_000_000_000;
pub(super) const TICKET: &str = "T.1";
pub(super) const CODE: &str = "igcc_00112233445566778899aabbccddeeff";
/// The session the fixture's launch turn started.
const SESSION: &str = "cse_013PYaBcF7nERGmV4xH7a2vX";
const ROUTINE: &str = "trig_01VgtdeaJ6BUA5cHB6B1SCN5";
const LAUNCH_OUTPUT: &str = include_str!("../../ignite_core/src/cli/fixtures/cloud_launch.json");

/// Run by the tests as a launch turn's supervisor: the launcher appends the spec file's path.
#[test]
#[ignore = "run by the tests in this module as a supervisor"]
fn role_supervisor() {
    let Some(spec) = std::env::args()
        .next_back()
        .filter(|arg| arg.ends_with("spec.json"))
    else {
        return;
    };
    println!();
    let _ = std::io::Write::flush(&mut std::io::stdout());
    std::process::exit(crate::supervise::supervise(Path::new(&spec)));
}

/// Run by the tests as `claude`: the arguments after `--` are the rig's directory and then
/// `claude`'s own arguments.
#[test]
#[ignore = "run by the tests in this module as claude"]
fn role_claude() {
    let mut args = std::env::args().skip_while(|arg| arg != "--").skip(1);
    let Some(dir) = args.next().map(PathBuf::from) else {
        return;
    };
    let args: Vec<String> = args.collect();
    let n = fs::read_to_string(dir.join("count")).map_or(0, |t| t.trim().parse().unwrap()) + 1;
    fs::write(dir.join("count"), n.to_string()).unwrap();
    fs::write(dir.join(format!("args.{n}")), args.join("\0")).unwrap();
    if args.iter().any(|arg| arg == "--cloud") {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).unwrap();
        fs::write(dir.join(format!("stdin.{n}")), text).unwrap();
    }
    // Finish libtest's status line before the scripted output.
    println!();
    if let Ok(output) = fs::read_to_string(dir.join(format!("output.{n}"))) {
        print!("{output}");
    }
    let exit = fs::read_to_string(dir.join(format!("exit.{n}")))
        .map_or(0, |text| text.trim().parse().unwrap());
    if exit != 0 {
        eprintln!("Error: scripted failure");
    }
    std::process::exit(exit);
}

/// [`ProgramCli`] with `claude` replaced by the scripted role.
struct Scripted {
    inner: ProgramCli,
    dir: PathBuf,
}

impl Scripted {
    fn command(&self, command: &[String]) -> Vec<String> {
        let mut scripted = vec![
            std::env::current_exe().unwrap().display().to_string(),
            "--exact".to_owned(),
            format!("{ROLES}role_claude"),
            "--ignored".to_owned(),
            "--nocapture".to_owned(),
            "--".to_owned(),
            self.dir.display().to_string(),
        ];
        assert_eq!(command[0], "claude");
        scripted.extend_from_slice(&command[1..]);
        scripted
    }
}

impl CloudCli for Scripted {
    fn turn(&self, ticket: &TicketId, command: &[String]) -> Result<String> {
        self.inner.turn(ticket, &self.command(command))
    }
    fn send(&self, command: &[String], text: &str) -> Result<()> {
        self.inner.send(&self.command(command), text)
    }
}

/// The hub as the launcher sees it.
#[derive(Default)]
pub(super) struct FakeCloudHub {
    pub(super) next: Mutex<Vec<NextReply>>,
    pub(super) asks: Mutex<Vec<MachineFree>>,
    pub(super) launches: Mutex<Vec<CloudLaunchRequest>>,
    pub(super) registered: Mutex<Vec<CloudSessionRegister>>,
    pub(super) released: Mutex<Vec<CloudSessionRelease>>,
    pub(super) routines: Mutex<BTreeMap<String, CloudRoutine>>,
    pub(super) status: Mutex<CloudStatus>,
    pub(super) tickets: Mutex<BTreeMap<TicketId, TicketDetail>>,
}

impl CloudHub for FakeCloudHub {
    fn next(&self, free: &MachineFree) -> Result<NextReply> {
        lock(&self.asks).push(free.clone());
        let mut next = lock(&self.next);
        Ok(if next.is_empty() {
            NextReply::Nothing(Some("the cloud is at its cap".to_owned()))
        } else {
            next.remove(0)
        })
    }
    fn launch(&self, request: &CloudLaunchRequest) -> Result<CloudLaunch> {
        lock(&self.launches).push(request.clone());
        Ok(CloudLaunch {
            ticket: request.ticket.clone(),
            tier: "light".to_owned(),
            code: CODE.to_owned(),
            code_expires_at: Timestamp::from_millis(START).plus_seconds(2000.0),
            listener: "https://hub.example:8444".to_owned(),
            provider: request.provider,
        })
    }
    fn register(&self, register: &CloudSessionRegister) -> Result<CloudSessionRegistered> {
        lock(&self.registered).push(register.clone());
        Ok(CloudSessionRegistered {
            session: register.session.clone(),
            accepted: true,
        })
    }
    fn release(&self, release: &CloudSessionRelease) -> Result<CloudSessionReleased> {
        lock(&self.released).push(release.clone());
        lock(&self.status)
            .sessions
            .retain(|open| open.ticket != release.ticket);
        Ok(CloudSessionReleased { released: true })
    }
    fn routine(&self, tier: &str) -> Result<Option<CloudRoutine>> {
        Ok(lock(&self.routines).get(tier).cloned())
    }
    fn set_routine(&self, tier: &str, routine: &CloudRoutine) -> Result<()> {
        lock(&self.routines).insert(tier.to_owned(), routine.clone());
        Ok(())
    }
    fn status(&self) -> Result<CloudStatus> {
        Ok(lock(&self.status).clone())
    }
    fn ticket(&self, ticket: &TicketId) -> Result<TicketDetail> {
        lock(&self.tickets)
            .get(ticket)
            .cloned()
            .ok_or_else(|| Error::NotFound(ticket.to_string()))
    }
}

struct Rig {
    dir: PathBuf,
    hub: Arc<FakeCloudHub>,
    clock: Arc<FakeClock>,
    costs: Arc<Mutex<Vec<(TicketId, TurnEvents)>>>,
    launcher: CloudLauncher,
}

pub(super) const CONFIG: &str = "[repository]\nremote = \"origin\"\nstaging = \"staging\"\n\
                      master = \"master\"\ntrees = \"trees\"\nchecks = \"checks\"\n\
                      [hub]\nurl = \"http://localhost:1\"\nproject = \"test\"\n\
                      [gate]\nthreshold = 0.01\n[machine.launcher]\n\
                      [pool.models.claude]\nlight = \"claude-light-1\"\nhaiku = \"claude-haiku-1\"\n\
                      [pool.cloud]\nlauncher = \"launcher\"\nenvironment = \"env_1\"\n\
                      repository = \"https://example.com/repo\"\nlaunch_tier = \"haiku\"\n\
                      listener = \"https://hub.example:8444\"\n";

impl Rig {
    fn new(name: &str) -> Rig {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-cloud-launch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let supervised = SupervisedLauncher::with_command(
            vec![
                std::env::current_exe().unwrap().display().to_string(),
                "--exact".to_owned(),
                format!("{ROLES}role_supervisor"),
                "--ignored".to_owned(),
                "--nocapture".to_owned(),
            ],
            dir.join("runs"),
        );
        let config = Config::parse("ignite.toml", CONFIG).unwrap();
        let hub = Arc::new(FakeCloudHub::default());
        let clock = Arc::new(FakeClock::new(Timestamp::from_millis(START)));
        let costs = Arc::new(Mutex::new(Vec::new()));
        let recorded = costs.clone();
        let launcher = CloudLauncher::new(
            &config,
            "LAUNCHER",
            LauncherParts {
                machine: MachineId::new("m-1").unwrap(),
                os: Os::Macos,
                hub: hub.clone(),
                cli: Arc::new(Scripted {
                    inner: ProgramCli {
                        launcher: Arc::new(supervised),
                        cwd: dir.clone(),
                    },
                    dir: dir.clone(),
                }),
                codex: None,
                clock: clock.clone(),
                costs: Box::new(move |ticket: &TicketId, events: &TurnEvents| {
                    lock(&recorded).push((ticket.clone(), events.clone()));
                }),
                home: dir.clone(),
            },
        )
        .unwrap();
        Rig {
            dir,
            hub,
            clock,
            costs,
            launcher,
        }
    }

    /// Scripts invocation `n` of `claude` to print `output` and exit with `exit`.
    fn script(&self, n: u32, output: &str, exit: i32) {
        fs::write(self.dir.join(format!("output.{n}")), output).unwrap();
        fs::write(self.dir.join(format!("exit.{n}")), exit.to_string()).unwrap();
    }

    fn invocations(&self) -> u32 {
        fs::read_to_string(self.dir.join("count")).map_or(0, |t| t.trim().parse().unwrap())
    }

    fn args(&self, n: u32) -> Vec<String> {
        let text = fs::read_to_string(self.dir.join(format!("args.{n}"))).unwrap();
        text.split('\0').map(str::to_owned).collect()
    }

    fn stdin(&self, n: u32) -> String {
        fs::read_to_string(self.dir.join(format!("stdin.{n}"))).unwrap()
    }

    fn reserve(&self) {
        lock(&self.hub.next).push(NextReply::Reserved(Reservation {
            ticket: TicketId::new(TICKET).unwrap(),
            machine: MachineId::new("cloud").unwrap(),
            session: SessionId::new("reservation-1").unwrap(),
            expires_at: Timestamp::from_millis(START).plus_seconds(600.0),
            code: "reservation-code".to_owned(),
            provider: Some("claude".to_owned()),
            master_blocker: false,
        }));
    }

    /// Stores the `light` tier's routine, made for the tier's model in `CONFIG`.
    fn store_routine(&self) {
        self.store_routine_of(Some("claude-light-1"), Some("staging"));
    }

    fn store_routine_of(&self, model: Option<&str>, revision: Option<&str>) {
        lock(&self.hub.routines).insert(
            "light".to_owned(),
            CloudRoutine {
                id: ROUTINE.to_owned(),
                created_at: Timestamp::from_millis(START),
                model: model.map(str::to_owned),
                revision: revision.map(str::to_owned),
            },
        );
    }

    /// The hub's view of the launched ticket: claimed by the session `claimed_after` seconds
    /// after the start, last posting at `post` seconds, if ever.
    fn open(&self, claimed_after: Option<f64>, post: Option<f64>) {
        let at = |seconds: f64| Timestamp::from_millis(START).plus_seconds(seconds);
        lock(&self.hub.status).sessions = vec![OpenCloudSession {
            ticket: TicketId::new(TICKET).unwrap(),
            provider: CloudProvider::Claude,
            session: claimed_after.map(|_| SESSION.to_owned()),
            since: at(claimed_after.unwrap_or(0.0)),
            last_post: post.map(at),
            last_progress: None,
        }];
    }

    fn released(&self) -> Vec<CloudSessionRelease> {
        lock(&self.hub.released).clone()
    }

    /// Launches the ticket from a stored routine: invocations 1 and 2.
    fn launched(name: &str) -> Rig {
        let rig = Rig::new(name);
        rig.store_routine();
        rig.reserve();
        rig.script(1, LAUNCH_OUTPUT, 0);
        rig.launcher.round().unwrap();
        assert_eq!(rig.invocations(), 2);
        rig
    }

    fn session() -> CloudSessionId {
        CloudSessionId::new(SESSION).unwrap()
    }
}

#[test]
fn cloud_launch_e2e_a_launch_fires_the_routine_and_sends_the_prompt_on_stdin() {
    let rig = Rig::launched("launch");
    let mut launch = vec![
        "-p",
        "--model",
        "claude-haiku-1",
        "--tools",
        "RemoteTrigger",
    ];
    launch.extend(["--allowedTools", "RemoteTrigger", "--system-prompt"]);
    let args = rig.args(1);
    assert_eq!(args[..8], launch);
    assert_eq!(
        args[9..],
        [
            "--output-format",
            "json",
            "Call RemoteTrigger run on trig_01VgtdeaJ6BUA5cHB6B1SCN5"
        ]
    );
    assert_eq!(rig.args(2), ["-p", "--cloud", SESSION]);
    let prompt = rig.stdin(2);
    assert!(
        prompt.contains(&format!(
            "`ignite start T.1 --cloud-code {CODE} --cloud-hub https://hub.example:8444`"
        )),
        "{prompt}"
    );

    // The hub asked on the cloud's behalf, then had the session registered.
    let ask = lock(&rig.hub.asks)[0].clone();
    assert!(ask.cloud && ask.explain);
    assert_eq!(lock(&rig.hub.launches)[0].reservation, "reservation-code");
    let registered = lock(&rig.hub.registered).clone();
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0].session, Rig::session());
    assert_eq!(registered[0].routine, ROUTINE);
    assert!(rig.released().is_empty());
    let followed = rig.launcher.followed();
    assert_eq!(followed.len(), 1);
    assert_eq!(followed[0].session, Rig::session());

    // The launch turn's cost went to the ticket.
    let costs = lock(&rig.costs).clone();
    assert_eq!(costs.len(), 1);
    assert_eq!(costs[0].0.as_str(), TICKET);
    assert!(costs[0].1.cost_usd.is_some());

    // The code is in no supervised run's records, and the launcher's state file is followed
    // by a launcher started again.
    let runs = fs::read_dir(rig.dir.join("runs")).unwrap().flatten();
    let runs: Vec<_> = runs.filter(|run| run.path().is_dir()).collect();
    assert_eq!(runs.len(), 1, "the launch turn ran supervised");
    for run in runs {
        for file in fs::read_dir(run.path()).unwrap().flatten() {
            let text = fs::read(file.path()).unwrap();
            assert!(
                !String::from_utf8_lossy(&text).contains(CODE),
                "{}",
                file.path().display()
            );
        }
    }
    let state = fs::read_to_string(rig.dir.join(STATE_FILE)).unwrap();
    assert!(state.contains(SESSION) && !state.contains(CODE), "{state}");
}

#[test]
fn cloud_launch_e2e_a_failed_launch_gives_the_ticket_back_and_a_failing_routine_is_made_again() {
    let rig = Rig::new("failed");
    rig.store_routine();
    let failed = json!({"type": "result", "subtype": "success", "is_error": true,
                        "result": "RemoteTrigger: 404 trigger not found", "total_cost_usd": 0.001});
    for n in 1..=2 {
        rig.reserve();
        rig.script(n, &format!("{failed}\n"), 1);
        rig.launcher.round().unwrap();
    }
    assert_eq!(rig.invocations(), 2);
    let released = rig.released();
    assert_eq!(released.len(), 2);
    assert_eq!(released[0].session, None);
    assert!(released[0].reason.contains("404"), "{}", released[0].reason);
    assert!(rig.launcher.followed().is_empty());
    assert!(lock(&rig.hub.registered).is_empty());

    // Two failures in a row: the next launch creates the routine again first.
    let created = "trig_02AbCdEfGhIjKlMnOpQrStUv";
    let reply = json!({"type": "result", "subtype": "success", "is_error": false,
                       "result": created});
    rig.reserve();
    rig.script(3, &format!("{reply}\n"), 0);
    rig.script(4, LAUNCH_OUTPUT, 0);
    rig.launcher.round().unwrap();
    let create = rig.args(3);
    let prompt = create.last().unwrap();
    assert!(prompt.starts_with("Call RemoteTrigger create with this body: "));
    assert!(prompt.contains("\"model\":\"claude-light-1\""), "{prompt}");
    assert!(prompt.contains("Reply READY and stop."), "{prompt}");
    assert_eq!(lock(&rig.hub.routines)["light"].id, created);
    assert_eq!(
        rig.args(4).last().unwrap(),
        &format!("Call RemoteTrigger run on {created}")
    );
    assert_eq!(rig.args(5), ["-p", "--cloud", SESSION]);
    assert_eq!(rig.launcher.followed().len(), 1);
}

/// A routine made for another model than the tier's, one stored before the model was kept, and
/// one that clones another branch than `[repository] staging` (or the default branch, stored
/// before the branch was kept) are created again before the launch; the new one records the
/// tier's model and the branch.
#[test]
fn cloud_launch_e2e_a_routine_of_another_model_is_made_again() {
    let cases = [
        ("stale", Some("claude-light-0"), Some("staging")),
        ("unknown", None, Some("staging")),
        ("branch", Some("claude-light-1"), Some("master")),
        ("default-branch", Some("claude-light-1"), None),
    ];
    for (name, stored, revision) in cases {
        let rig = Rig::new(name);
        rig.store_routine_of(stored, revision);
        let created = "trig_03AbCdEfGhIjKlMnOpQrStUv";
        let reply = json!({"type": "result", "subtype": "success", "is_error": false,
                           "result": created});
        rig.reserve();
        rig.script(1, &format!("{reply}\n"), 0);
        rig.script(2, LAUNCH_OUTPUT, 0);
        rig.launcher.round().unwrap();
        let create = rig.args(1);
        let prompt = create.last().unwrap();
        assert!(
            prompt.starts_with("Call RemoteTrigger create with this body: "),
            "{prompt}"
        );
        assert!(prompt.contains("\"model\":\"claude-light-1\""), "{prompt}");
        assert!(prompt.contains("\"revision\":\"staging\""), "{prompt}");
        let routine = lock(&rig.hub.routines)["light"].clone();
        assert_eq!(routine.id, created);
        assert_eq!(routine.model.as_deref(), Some("claude-light-1"));
        assert_eq!(routine.revision.as_deref(), Some("staging"));
        assert_eq!(
            rig.args(2).last().unwrap(),
            &format!("Call RemoteTrigger run on {created}")
        );
    }
}

#[test]
fn cloud_launch_e2e_a_reply_that_is_not_a_session_id_gives_the_ticket_back_unprompted() {
    let rig = Rig::new("invalid");
    rig.store_routine();
    rig.reserve();
    let reply = json!({"type": "result", "subtype": "success", "is_error": false,
                       "result": "Started cse_013PYaBcF7nERGmV4xH7a2vX for you"});
    rig.script(1, &format!("{reply}\n"), 0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.invocations(), 1, "no prompt was sent");
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert!(
        released[0].reason.contains("not a cloud session ID"),
        "{}",
        released[0].reason
    );
    assert!(lock(&rig.hub.registered).is_empty());
}

#[test]
fn cloud_launch_e2e_a_tell_reaches_the_session_on_stdin_with_the_fixed_prefix() {
    let rig = Rig::launched("tell");
    rig.open(Some(30.0), Some(60.0));
    let text = "-rebase before you land";
    let detail: TicketDetail = serde_json::from_value(json!({
        "id": TICKET, "parent": null, "next_child": 1, "title": "Secret title",
        "body": "", "type": "task", "status": "in_progress", "priority": 2,
        "assignee": "cloud-worker", "labels": [], "defer_until": null, "close_reason": null,
        "created_at": "2027-01-01T00:00:00.000Z", "created_by": "test",
        "updated_at": "2027-01-01T00:00:00.000Z", "closed_at": null, "version": 1,
        "session": "cloud-worker", "edges": [], "children": [], "ready": false,
        "blocked_by": [], "metadata": {"tell": 2},
        "comments": [
            {"ticket": TICKET, "n": 1, "author": "a", "text": "before the claim",
             "at": Timestamp::from_millis(START).to_string()},
            {"ticket": TICKET, "n": 2, "author": "a", "text": text,
             "at": Timestamp::from_millis(START).plus_seconds(100.0).to_string()},
        ],
    }))
    .unwrap();
    lock(&rig.hub.tickets).insert(TicketId::new(TICKET).unwrap(), detail);
    rig.clock.advance(120.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.invocations(), 3);
    assert_eq!(rig.args(3), ["-p", "--cloud", SESSION]);
    let sent = rig.stdin(3);
    assert_eq!(
        sent,
        message_text(&told_text(&TicketId::new(TICKET).unwrap(), 2, text, false))
    );
    assert!(sent.starts_with(MESSAGE_PREFIX));
    // It is sent once.
    rig.clock.advance(15.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.invocations(), 3);
}

#[test]
fn cloud_launch_e2e_a_stalled_session_is_woken_once_then_its_ticket_taken_back() {
    let rig = Rig::launched("stall");
    rig.open(Some(30.0), Some(60.0));
    rig.clock.advance(60.0 + 1799.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.invocations(), 2);
    rig.clock.advance(1.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.invocations(), 3);
    assert_eq!(rig.args(3), ["-p", "--cloud", SESSION]);
    assert_eq!(rig.stdin(3), wake_text(TICKET));

    rig.clock.advance(1799.0);
    rig.launcher.round().unwrap();
    assert!(rig.released().is_empty());
    rig.clock.advance(1.0);
    rig.launcher.round().unwrap();
    assert_eq!(rig.invocations(), 3, "one wake message only");
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].session, Some(Rig::session()));
    // The give-back names the ticket's saved-work ref, which the hub records when the session
    // sent its committed work there.
    let prefix = Config::parse("ignite.toml", CONFIG).unwrap();
    let saved = format!("{}{TICKET}", prefix.repository.saved_prefix());
    assert_eq!(released[0].saved.as_deref(), Some(saved.as_str()));
    assert!(
        released[0].reason.contains("wake"),
        "{}",
        released[0].reason
    );
    assert!(rig.launcher.followed().is_empty());
}

#[test]
fn cloud_launch_e2e_a_session_that_never_posts_is_given_back_after_thirty_minutes() {
    let rig = Rig::launched("silent");
    rig.open(None, None);
    rig.clock.advance(1799.0);
    rig.launcher.round().unwrap();
    assert!(rig.released().is_empty());
    rig.clock.advance(1.0);
    rig.launcher.round().unwrap();
    let released = rig.released();
    assert_eq!(released.len(), 1);
    assert!(
        released[0].reason.contains("30 minutes"),
        "{}",
        released[0].reason
    );
    // A ticket the hub no longer counts as open is forgotten without a release.
    let rig = Rig::launched("ended");
    lock(&rig.hub.status).sessions.clear();
    rig.launcher.round().unwrap();
    assert!(rig.released().is_empty());
    assert!(rig.launcher.followed().is_empty());
}

#[test]
fn only_the_named_machine_launches() {
    let config = Config::parse("ignite.toml", CONFIG).unwrap();
    assert!(CloudLauncher::launches(&config, "Launcher"));
    assert!(!CloudLauncher::launches(&config, "other"));
}
