//! [`ProgramCli`]: the launcher's real way of running `claude`.
//!
//! A launch or create turn is a supervised command, like a CLI worker's turn: it has a run
//! directory with its output log, a hang limit, and the ticket it is for. Its command line holds
//! no secret, so the run's `spec.json` may record it.
//!
//! A message (the ticket prompt, a tell, the wake message) is written to the standard input of a
//! short `claude -p --cloud <session>` process that this module starts and waits for, so its text
//! is never on a command line and never in a run's records.
//!
//! [`ProgramCodex`] reaches the native Codex Cloud client through an adapter program, the same
//! way: each call starts `<program> <operation>`, writes one JSON request to its standard input
//! and reads one JSON reply, the last line of its standard output. The request carries the
//! protocol version and the client version the launcher was built for, and the reply must carry
//! the same two, so that an adapter built on another client is refused rather than trusted. The
//! command line holds only the operation's name. The adapter holds its own sign-in, and the
//! launcher passes it no credential.
//!
//! ```text
//! prewarm  {"environment": "asenvcfg_..."}             -> {"thread": "<uuid>"}
//! submit   {"thread", "message", "text"}               -> {}
//! status   {"thread", "message"?}                      -> {"admitted"?, "turn": {"state", ...}}
//!          a running turn may name its start, "started_at_s" (Unix seconds); other fields of
//!          the turn are ignored
//! failure                                              -> {"ok": false, "error", "outcome"?}
//! ```
//!
//! A failed submit says `"outcome": "rejected"` when nothing was sent. Any other failure of a
//! submit, a timeout among them, leaves its outcome unknown. Text the adapter prints is
//! scrubbed of every long word of the submitted text before it reaches an error, so neither the
//! code nor the prompt reaches a log through an adapter that echoes its input.
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use ignite_core::config::{CODEX_CLIENT_VERSION, CODEX_PROTOCOL};
use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_core::protocol::Class;
use ignite_core::traits::{CommandSpec, Error, Launcher, Result};

use super::{CloudCli, CodexCloud, CodexStatus, CodexTurn, SubmitError};

/// Seconds a launch or create turn may run before its supervisor ends it. One takes about ten
/// seconds.
const TURN_LIMIT_S: u64 = 300;
/// How long a message may take to send. One takes about a second.
const SEND_LIMIT: Duration = Duration::from_secs(60);
/// How long a call to the Codex adapter may take. A prewarm or a submission takes seconds.
const CODEX_LIMIT: Duration = Duration::from_secs(120);
/// The most characters of an adapter's error text kept in an error.
const ERROR_CHARS: usize = 300;
/// Words of a submitted text at least this long are scrubbed from the adapter's error text: the
/// code is one such word.
const SECRET_WORD: usize = 12;
/// How often a sending process is checked for its exit.
const SEND_POLL: Duration = Duration::from_millis(50);

/// Runs `claude` for the launcher: turns under `launcher`'s supervisors, in `cwd`.
pub struct ProgramCli {
    pub launcher: Arc<dyn Launcher>,
    pub cwd: PathBuf,
}

impl CloudCli for ProgramCli {
    fn turn(&self, ticket: &TicketId, command: &[String]) -> Result<String> {
        let spec = CommandSpec {
            args: command.to_vec(),
            cwd: self.cwd.clone(),
            env: Vec::new(),
            class: Class::Agent,
            cores: 0,
            resources: Vec::new(),
            grows: false,
            tree: None,
            ticket: Some(ticket.clone()),
            hang_limit_s: Some(TURN_LIMIT_S),
            reserve: None,
        };
        let result = self.launcher.run(&spec);
        std::fs::read_to_string(&result.output).map_err(|e| {
            Error::Io(format!(
                "the turn's output {} cannot be read: {e}",
                result.output.display()
            ))
        })
    }

    fn send(&self, command: &[String], text: &str) -> Result<()> {
        let (program, args) = command
            .split_first()
            .ok_or_else(|| Error::Invalid("no program to send with".to_owned()))?;
        let mut child = Command::new(program)
            .args(args)
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Io(format!("{program} cannot be run: {e}")))?;
        let written = child
            .stdin
            .take()
            .map(|mut stdin| stdin.write_all(text.as_bytes()));
        let exit = wait(&mut child, SEND_LIMIT)?;
        if let Some(Err(error)) = written {
            return Err(Error::Io(format!("the message was not written: {error}")));
        }
        if exit {
            return Ok(());
        }
        let mut printed = String::new();
        for stream in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read>),
        ]
        .into_iter()
        .flatten()
        {
            let _ = stream.take(4096).read_to_string(&mut printed);
        }
        Err(Error::Invalid(format!(
            "{program} failed: {}",
            printed.split_whitespace().collect::<Vec<_>>().join(" ")
        )))
    }
}

/// Waits for `child` to exit, for at most `limit`, and returns whether it succeeded. One that
/// runs longer is ended.
fn wait(child: &mut Child, limit: Duration) -> Result<bool> {
    let began = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| Error::Io(e.to_string()))? {
            return Ok(status.success());
        }
        if began.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Io(format!(
                "it took longer than {} seconds and was ended",
                limit.as_secs()
            )));
        }
        std::thread::sleep(SEND_POLL);
    }
}

/// Runs the native Codex Cloud adapter program for the launcher, in `cwd`.
pub struct ProgramCodex {
    /// The adapter program, then any arguments that come before the operation's name.
    pub command: Vec<String>,
    pub cwd: PathBuf,
}

/// The adapter's reply, whatever the operation.
#[derive(Debug, Deserialize)]
struct Reply {
    protocol: u32,
    client: String,
    #[serde(default = "succeeded")]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    outcome: Option<String>,
    #[serde(default)]
    thread: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    admitted: Option<bool>,
    #[serde(default)]
    turn: Option<CodexTurn>,
}

fn succeeded() -> bool {
    true
}

/// How a call to the adapter failed.
enum CallError {
    /// The adapter answered that it failed; `rejected` when it said nothing was sent.
    Failed { error: String, rejected: bool },
    /// No reply that this launcher can trust: it could not start, timed out, printed no reply,
    /// or answered with another protocol or client.
    NoReply(String),
}

impl CallError {
    fn text(self) -> String {
        match self {
            Self::Failed { error, .. } | Self::NoReply(error) => error,
        }
    }
}

impl ProgramCodex {
    fn program(&self) -> &str {
        self.command
            .first()
            .map_or("the Codex adapter", String::as_str)
    }

    /// Runs `operation` with the request `fields`. `secrets` are texts in the request whose long
    /// words must not appear in an error.
    fn call(
        &self,
        operation: &str,
        fields: Value,
        secrets: &[&str],
    ) -> std::result::Result<Reply, CallError> {
        let mut request = json!({"protocol": CODEX_PROTOCOL, "client": CODEX_CLIENT_VERSION});
        if let (Some(request), Value::Object(fields)) = (request.as_object_mut(), fields) {
            request.extend(fields);
        }
        let (exit, stdout, stderr) = self
            .run(operation, &request.to_string())
            .map_err(|e| CallError::NoReply(format!("{} {operation}: {e}", self.program())))?;
        let reply = stdout
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .and_then(|line| serde_json::from_str::<Reply>(line).ok());
        let Some(reply) = reply else {
            let printed = scrub(&format!("{stdout} {stderr}"), secrets);
            return Err(CallError::NoReply(format!(
                "{} {operation} printed no reply (exit {}): {printed}",
                self.program(),
                if exit { "success" } else { "failure" }
            )));
        };
        if reply.protocol != CODEX_PROTOCOL || reply.client != CODEX_CLIENT_VERSION {
            return Err(CallError::NoReply(format!(
                "{} speaks protocol {} on client {}, but this Ignite speaks protocol \
                 {CODEX_PROTOCOL} on client {CODEX_CLIENT_VERSION}",
                self.program(),
                reply.protocol,
                reply.client
            )));
        }
        if !reply.ok || !exit {
            let error = reply.error.as_deref().unwrap_or("no reason given");
            return Err(CallError::Failed {
                error: scrub(error, secrets),
                rejected: reply.outcome.as_deref() == Some("rejected"),
            });
        }
        Ok(reply)
    }

    /// Starts `<program> <operation>`, writes `request` to its standard input, and returns
    /// whether it exited successfully with what it printed on each stream.
    fn run(&self, operation: &str, request: &str) -> Result<(bool, String, String)> {
        let (program, args) = self
            .command
            .split_first()
            .ok_or_else(|| Error::Invalid("no Codex adapter program".to_owned()))?;
        let mut child = Command::new(program)
            .args(args)
            .arg(operation)
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Io(format!("cannot be run: {e}")))?;
        // Each stream is read on its own thread, so a full pipe never stops the adapter.
        let read = |stream: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut text = String::new();
                if let Some(stream) = stream {
                    let _ = stream.take(1 << 20).read_to_string(&mut text);
                }
                text
            })
        };
        let stdout = read(child.stdout.take().map(|s| Box::new(s) as _));
        let stderr = read(child.stderr.take().map(|s| Box::new(s) as _));
        let written = child
            .stdin
            .take()
            .map(|mut stdin| stdin.write_all(request.as_bytes()));
        let exit = wait(&mut child, CODEX_LIMIT)?;
        if let Some(Err(error)) = written {
            return Err(Error::Io(format!("the request was not written: {error}")));
        }
        let joined = |handle: std::thread::JoinHandle<String>| handle.join().unwrap_or_default();
        Ok((exit, joined(stdout), joined(stderr)))
    }
}

impl CodexCloud for ProgramCodex {
    fn prewarm(&self, environment: &str, model: &str) -> Result<CloudSessionId> {
        let reply = self
            .call(
                "prewarm",
                json!({ "environment": environment, "model": model }),
                &[],
            )
            .map_err(|e| Error::Invalid(e.text()))?;
        if reply.model.as_deref() != Some(model) {
            let actual = reply.model.as_deref().unwrap_or("no model");
            return Err(Error::Invalid(format!(
                "Codex prewarmed {actual} instead of the requested {model}"
            )));
        }
        let thread = reply.thread.unwrap_or_default();
        CloudSessionId::new(&thread)
            .ok()
            .filter(CloudSessionId::is_codex_thread)
            .ok_or_else(|| Error::Invalid(format!("the prewarm named no thread UUID: {thread}")))
    }

    fn submit(
        &self,
        thread: &CloudSessionId,
        message: &str,
        text: &str,
    ) -> std::result::Result<(), SubmitError> {
        let fields = json!({ "thread": thread, "message": message, "text": text });
        match self.call("submit", fields, &[text]) {
            Ok(_) => Ok(()),
            Err(CallError::Failed {
                error,
                rejected: true,
            }) => Err(SubmitError::Rejected(error)),
            Err(other) => Err(SubmitError::Unknown(other.text())),
        }
    }

    fn status(&self, thread: &CloudSessionId, message: Option<&str>) -> Result<CodexStatus> {
        let fields = json!({ "thread": thread, "message": message });
        let reply = self
            .call("status", fields, &[])
            .map_err(|e| Error::Invalid(e.text()))?;
        let turn = reply
            .turn
            .ok_or_else(|| Error::Invalid("the status named no turn state".to_owned()))?;
        if message.is_some() && reply.admitted.is_none() {
            return Err(Error::Invalid(
                "the status did not say whether the message was admitted".to_owned(),
            ));
        }
        Ok(CodexStatus {
            admitted: reply.admitted,
            turn,
        })
    }
}

/// `text` on one line, at most [`ERROR_CHARS`] characters, with every word of `secrets` of at
/// least [`SECRET_WORD`] characters replaced.
fn scrub(text: &str, secrets: &[&str]) -> String {
    let mut scrubbed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for secret in secrets {
        let trim = |c: char| !c.is_alphanumeric() && c != '_' && c != '-';
        for word in secret
            .split_whitespace()
            .map(|word| word.trim_matches(trim))
        {
            if word.chars().count() >= SECRET_WORD {
                scrubbed = scrubbed.replace(word, "[redacted]");
            }
        }
    }
    scrubbed.chars().take(ERROR_CHARS).collect()
}
