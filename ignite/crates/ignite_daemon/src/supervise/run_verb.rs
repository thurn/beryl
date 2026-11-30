//! `ignite run`: runs any heavy command with cores from the daemon, and records it.
//!
//! The command gets a hang limit like the checks do ([`DEFAULT_HANG_LIMIT_S`], or `--hang-limit`),
//! so a command that never ends does not keep its cores forever. It is also ended when the
//! client that asked for it disconnects before the command finishes, as when an agent's tool
//! call is killed: nobody is left to read the result, and the command would otherwise run on
//! with its cores.
//!
//! A worker's verb counts as stuck after 45 minutes (see `crate::dispatchd`), which a match or
//! a test suite of several hours always passes. A run that passes `--hang-limit` declares how
//! long it may take, and is judged by its progress instead: it counts as stuck only when it
//! reports no new progress for 30 minutes. The command reports progress by writing a line to the
//! file that `IGNITE_PROGRESS_FILE` names, and that line becomes the verb's step.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use ignite_core::ids::TicketId;
use ignite_core::protocol::Class;
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::traits::{CommandSpec, RunResult};

use crate::handles::Handles;
use crate::server::{Context, Verb};
use crate::steps::Activity;

/// The environment variable that names the file a command writes its progress to.
pub const PROGRESS_ENV: &str = "IGNITE_PROGRESS_FILE";

/// How often the progress file is read.
const PROGRESS_POLL: Duration = Duration::from_secs(30);

/// The step of a run that declared its hang limit, until its command first reports progress.
const NO_PROGRESS_YET: &str = "no progress reported yet";

/// The longest progress line kept as a step, in characters.
const PROGRESS_CHARS: usize = 120;

/// Command tokens after `--` in an `ignite run` request, or `None` when none are given.
fn run_command(args: &[String]) -> Option<&[String]> {
    let pos = args.iter().position(|arg| arg == "--")?;
    let cmd = &args[pos + 1..];
    (!cmd.is_empty()).then_some(cmd)
}

/// Refuses a second `ignite run` of a command already running in the same tree (or session when
/// outside a tree), naming the active handle so the caller waits on or stops it instead of
/// holding duplicate cores.
pub(crate) fn duplicate_run_reply(
    handles: &Handles,
    ctx: &Context,
    req: &Request,
) -> Option<Reply> {
    if req.verb != "run" {
        return None;
    }
    let command = run_command(&req.args)?;
    let (handle, _) = handles
        .running_args("run", ctx.tree.as_ref(), ctx.session.as_ref())
        .into_iter()
        .find(|(_, args)| run_command(args) == Some(command))?;
    let shown = command.join(" ");
    Some(Reply::text(
        Exit::Conflict,
        format!(
            "running  `{shown}` is already running as {handle}\n\
             next     run `ignite wait {handle}`, or `ignite stop {handle}` before starting another\n"
        ),
    ))
}

/// Seconds after which `ignite run` ends a command that is still running, unless `--hang-limit`
/// says otherwise. Generous, because `run` is used for long builds and test runs: it is there
/// so that a command that hangs does not keep its cores for days.
pub const DEFAULT_HANG_LIMIT_S: u64 = 3 * 3600;

/// Seconds in a time given as a number of seconds, or with the suffix `s`, `m` or `h`.
fn parse_span(text: &str) -> Option<u64> {
    let (number, unit) = match text.char_indices().last()? {
        (at, 's') => (&text[..at], 1),
        (at, 'm') => (&text[..at], 60),
        (at, 'h') => (&text[..at], 3600),
        _ => (text, 1),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .filter(|seconds| *seconds > 0)
}

/// The hang limit, in seconds, that a running `ignite run` request's arguments declare, or
/// `None` when they give no `--hang-limit`. The stall watch uses it in place of its own age
/// limit for that verb.
pub fn declared_limit_s(args: &[String]) -> Option<u64> {
    parse_run_args(args)
        .ok()
        .filter(|args| args.declared)
        .map(|args| args.hang_limit_s)
}

/// `ignite run`: runs any heavy command with cores from the daemon, and records it.
pub struct RunVerb;

/// The lines of a command's output that `ignite run` prints, from its end.
const TAIL_LINES: usize = 30;

/// `ignite run`'s arguments:
/// `[--class C] [--ticket ID] [--cores N] [--grows] [--hang-limit T] -- <command>`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RunArgs {
    class: Class,
    ticket: Option<TicketId>,
    cores: Option<u32>,
    /// The command rereads `IGNITE_CORES_FILE` while it runs, so its grant may grow.
    grows: bool,
    /// Seconds after which the command is ended as hung.
    hang_limit_s: u64,
    /// Whether `--hang-limit` was given, which makes the run judged by its progress.
    declared: bool,
    command: Vec<String>,
}

fn parse_run_args(args: &[String]) -> Result<RunArgs, String> {
    let mut parsed = RunArgs {
        class: Class::Agent,
        ticket: None,
        cores: None,
        grows: false,
        hang_limit_s: DEFAULT_HANG_LIMIT_S,
        declared: false,
        command: Vec::new(),
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--" => {
                parsed.command = rest.cloned().collect();
                break;
            }
            "--class" => {
                let name = value()?;
                parsed.class = serde_json::from_value(serde_json::Value::String(name.clone()))
                    .map_err(|_| format!("unknown class: {name}"))?;
            }
            "--ticket" => {
                let id = value()?;
                parsed.ticket = Some(TicketId::new(id).map_err(|e| e.to_string())?);
            }
            "--cores" => {
                let n = value()?;
                parsed.cores = Some(n.parse().map_err(|_| format!("not a core count: {n}"))?);
            }
            "--grows" => parsed.grows = true,
            "--hang-limit" => {
                let n = value()?;
                parsed.hang_limit_s = parse_span(&n)
                    .ok_or_else(|| format!("not a time such as 5400, 90m or 8h: {n}"))?;
                parsed.declared = true;
            }
            other => return Err(format!("unexpected argument: {other}")),
        }
    }
    if parsed.command.is_empty() {
        return Err(
            "usage: ignite run [--class C] [--ticket ID] [--cores N] [--grows] [--hang-limit T] -- \
             <command>"
                .into(),
        );
    }
    Ok(parsed)
}

impl Verb for RunVerb {
    fn name(&self) -> &'static str {
        "run"
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let args = match parse_run_args(&req.args) {
            Ok(args) => args,
            Err(message) => return Reply::text(Exit::Usage, message),
        };
        // The scheduler holds a command to two thirds of the machine and shares what is free,
        // so asking for every core means "as many as I may have".
        let cores = args.cores.unwrap_or_else(|| {
            thread::available_parallelism().map_or(1, |n| u32::try_from(n.get()).unwrap_or(1))
        });
        let progress = progress_path();
        let spec = CommandSpec {
            args: args.command.clone(),
            cwd: req.cwd.clone(),
            env: vec![(PROGRESS_ENV.to_owned(), progress.display().to_string())],
            class: args.class,
            cores,
            resources: Vec::new(),
            grows: args.grows,
            tree: ctx.tree.clone(),
            ticket: args.ticket,
            hang_limit_s: Some(args.hang_limit_s),
            reserve: None,
        };
        let activity = crate::steps::current();
        if args.declared
            && let Some(activity) = &activity
        {
            activity.set_step(NO_PROGRESS_YET);
        }
        let (finished, heard_finish) = channel::<()>();
        let result = thread::scope(|scope| {
            if let Some(activity) = &activity {
                let progress = &progress;
                scope.spawn(move || watch_progress(progress, activity, &heard_finish));
            }
            // The client's connection is probed until its request is handed to a handle.
            let result = match crate::server::caller_probe() {
                Some(gone) => ctx.launcher.run_until(&spec, &*gone),
                None => ctx.launcher.run(&spec),
            };
            drop(finished);
            result
        });
        let _ = std::fs::remove_file(&progress);
        let mut reply = render(&args.command, &result);
        if let Some(hint) = express_hint(ctx, &req.cwd) {
            let _ = writeln!(reply.text, "hint     {hint}");
        }
        reply
    }
}

/// A path for one run's progress file, unique among the runs of every process on the machine.
/// The command creates the file when it first writes to it.
fn progress_path() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let count = NEXT.fetch_add(1, Ordering::Relaxed);
    // The launcher makes the command's run directory itself and does not tell its caller where,
    // so the file goes in the system's temporary directory.
    #[allow(clippy::disallowed_methods)]
    std::env::temp_dir().join(format!(
        "ignite-progress-{}-{count}.txt",
        std::process::id()
    ))
}

/// Makes the last line of the progress file at `path` the step of `activity` whenever that line
/// changes, reading the file at once and then every [`PROGRESS_POLL`] until `finished`
/// hears the command end. The step's age is what the stall watch measures, so a command that
/// keeps writing new lines is never stuck.
fn watch_progress(path: &Path, activity: &Activity, finished: &Receiver<()>) {
    let mut shown: Option<String> = None;
    loop {
        if let Some(line) = read_progress(path)
            && shown.as_ref() != Some(&line)
        {
            activity.set_step(&format!("progress: {line}"));
            shown = Some(line);
        }
        match finished.recv_timeout(PROGRESS_POLL) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The last line of the progress file that is not blank, cut to [`PROGRESS_CHARS`].
pub(crate) fn read_progress(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().map(str::trim).rfind(|line| !line.is_empty())?;
    Some(line.chars().take(PROGRESS_CHARS).collect())
}

/// A hint naming `ignite test` of the express families, for a command run in the express
/// commands' directory of a build tree. Such a command asks the scheduler for cores like any
/// build, and on 2026-11-18 Ignite's own test build waited minutes for them behind other
/// builds, while `ignite test` of those families runs on the express cores the scheduler never
/// hands out (see `crate::checks::express`).
fn express_hint(ctx: &Context, cwd: &Path) -> Option<String> {
    let express = ctx.config.express.as_ref()?;
    if express.families.is_empty() {
        return None;
    }
    let registered = ctx.tree.as_ref().and_then(|tree| {
        cwd.ancestors().find(|dir| {
            dir.file_name().is_some_and(|name| name == tree.as_str()) && dir.join(".git").is_file()
        })
    });
    let in_dir = if let Some(root) = registered {
        cwd.strip_prefix(root)
            .is_ok_and(|rest| rest.starts_with(&express.dir))
    } else {
        let default = ctx.repo.join(&ctx.config.repository.trees);
        cwd.strip_prefix(default).is_ok_and(|rest| {
            rest.components()
                .skip(1)
                .collect::<std::path::PathBuf>()
                .starts_with(&express.dir)
        })
    };
    let names: Vec<String> = express.families.iter().map(|f| format!("{f}:")).collect();
    in_dir.then(|| {
        format!(
            "`ignite test {}` runs Ignite's checks on reserved cores when your tree changes \
             only Ignite",
            names.join(" ")
        )
    })
}

/// The reply for a finished command: the verdict, the end of its output and where the rest is.
fn render(command: &[String], result: &RunResult) -> Reply {
    let shown = command.join(" ");
    let shown = if shown.chars().count() > 60 {
        format!("{}...", shown.chars().take(57).collect::<String>())
    } else {
        shown
    };
    let status = match (result.hung, result.exit) {
        (true, _) => "hung, and was ended at its hang limit".to_owned(),
        (_, Some(code)) => format!("exit {code}"),
        (_, None) => "ended by a signal".to_owned(),
    };
    let (verdict, exit) = if result.exit == Some(0) && !result.hung {
        ("ran", Exit::Success)
    } else {
        ("failed", Exit::CheckFailed)
    };
    let mut text = format!(
        "{verdict:<8} {shown} in {:.0} s: {status}\n",
        result.usage.wall_s
    );
    for line in tail(&result.output, TAIL_LINES) {
        text.push_str(&line);
        text.push('\n');
    }
    let _ = writeln!(text, "output   {}", result.output.display());
    Reply {
        exit,
        text,
        json: Some(serde_json::json!({
            "exit": result.exit,
            "output": result.output,
            "usage": result.usage,
        })),
        handle: None,
    }
}

/// The last `lines` lines of a file, read from at most its last 64 KiB.
fn tail(path: &Path, lines: usize) -> Vec<String> {
    const WINDOW: u64 = 64 * 1024;
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    if file
        .seek(SeekFrom::Start(len.saturating_sub(WINDOW)))
        .is_err()
    {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
