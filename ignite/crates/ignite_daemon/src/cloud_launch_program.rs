//! [`ProgramCli`]: the launcher's real way of running `claude`.
//!
//! A launch or create turn is a supervised command, like a CLI worker's turn: it has a run
//! directory with its output log, a hang limit, and the ticket it is for. Its command line holds
//! no secret, so the run's `spec.json` may record it.
//!
//! A message (the ticket prompt, a tell, the wake message) is written to the standard input of a
//! short `claude -p --cloud <session>` process that this module starts and waits for, so its text
//! is never on a command line and never in a run's records.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ignite_core::ids::TicketId;
use ignite_core::protocol::Class;
use ignite_core::traits::{CommandSpec, Error, Launcher, Result};

use super::CloudCli;

/// Seconds a launch or create turn may run before its supervisor ends it. One takes about ten
/// seconds.
const TURN_LIMIT_S: u64 = 300;
/// How long a message may take to send. One takes about a second.
const SEND_LIMIT: Duration = Duration::from_secs(60);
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
        let exit = wait(&mut child)?;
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

/// Waits for `child` to exit, for at most [`SEND_LIMIT`], and returns whether it succeeded. One
/// that runs longer is ended.
fn wait(child: &mut Child) -> Result<bool> {
    let began = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| Error::Io(e.to_string()))? {
            return Ok(status.success());
        }
        if began.elapsed() > SEND_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Io(format!(
                "sending took longer than {} seconds and was ended",
                SEND_LIMIT.as_secs()
            )));
        }
        std::thread::sleep(SEND_POLL);
    }
}
