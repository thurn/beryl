//! Running delegated commands on a fleet machine (see [`ignite_core::protocol::delegation`]).
//!
//! A machine runs the delegates of `[pool.cloud.delegates]` whose capability it offers
//! ([`served`]). Its loop asks the hub for one command at a time ([`DelegateHub::next`]), runs
//! it ([`run`]) and sends the result back. The arguments came from a cloud session, so they are
//! checked against this machine's own `ignite.toml` ([`Delegate::check`]) before anything runs,
//! the program runs without a shell in the main checkout, and only files inside the delegate's
//! root folder, of the kinds it lists, that the command printed the path of are sent back.
//!
//! [`session`] holds the cloud session's side: sending the request and waiting for the result.

pub mod session;

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ignite_core::config::{Config, Delegate};
use ignite_core::protocol::delegation::{
    DelegationAsk, DelegationFile, DelegationJob, DelegationResult, MAX_FILES, MAX_OUTPUT_BYTES,
    MAX_RESULT_BYTES, encode, is_relative_file,
};
use ignite_core::traits::Result;

/// How long a delegated command may run before it is killed. It is under the hub's own wait
/// for a result, so the session hears why.
pub const RUN_FOR: Duration = Duration::from_secs(240);

/// How long the loop waits before asking again after the hub had nothing.
pub const ASK_EVERY: Duration = Duration::from_secs(3);

/// The hub as the loop that runs delegated commands sees it.
pub trait DelegateHub {
    /// The oldest command of a delegate this machine runs, now marked as run here.
    fn next(&self, ask: &DelegationAsk) -> Result<Option<DelegationJob>>;
    /// Sends the result of command `id`, laid out by [`encode`].
    fn finish(&self, id: &str, body: &[u8]) -> Result<()>;
}

/// The delegates the machine `hostname` runs: those whose capability it offers.
pub fn served(config: &Config, hostname: &str) -> Vec<String> {
    let Some(cloud) = &config.pool.cloud else {
        return Vec::new();
    };
    let offers = config.machine_offers(hostname);
    cloud
        .delegates
        .iter()
        .filter(|(_, delegate)| offers.contains(delegate.capability.as_str()))
        .map(|(name, _)| name.clone())
        .collect()
}

/// What the loop needs to run a command: the configuration, the checkout it runs in, the
/// machine's name, its home folder and environment.
pub struct Runner {
    pub config: Config,
    pub repo: PathBuf,
    pub machine: String,
    pub home: PathBuf,
    pub lookup: fn(&str) -> Option<String>,
}

impl Runner {
    /// One round of the loop: asks the hub for a command, runs it and sends its result.
    /// Returns whether there was one.
    pub fn round(&self, hub: &dyn DelegateHub) -> Result<bool> {
        let names = served(&self.config, &self.machine);
        if names.is_empty() {
            return Ok(false);
        }
        let Some(job) = hub.next(&DelegationAsk { names })? else {
            return Ok(false);
        };
        eprintln!(
            "ignite: running delegated command {} for {} ({}): {} {}",
            job.id,
            job.session,
            job.ticket,
            job.name,
            job.args.join(" ")
        );
        let body = self.run(&job);
        hub.finish(&job.id, &body)?;
        Ok(true)
    }

    /// Runs `job` and returns its result laid out by [`encode`]. A command that may not run
    /// returns a result that says why.
    pub fn run(&self, job: &DelegationJob) -> Vec<u8> {
        let delegate = self
            .config
            .pool
            .cloud
            .as_ref()
            .and_then(|cloud| cloud.delegates.get(&job.name));
        let Some(delegate) = delegate else {
            return self.refuse(format!(
                "`{}` is not a delegate in this machine's ignite.toml",
                job.name
            ));
        };
        if let Err(why) = delegate.check(&job.args) {
            return self.refuse(why);
        }
        let (mut result, contents) = self.execute(delegate, &job.args);
        result.machine.clone_from(&self.machine);
        encode(&result, &contents)
    }

    /// A result that says why a command was not run.
    fn refuse(&self, why: String) -> Vec<u8> {
        let result = DelegationResult {
            machine: self.machine.clone(),
            ..DelegationResult::failed(why)
        };
        encode(&result, &[])
    }

    fn execute(&self, delegate: &Delegate, args: &[String]) -> (DelegationResult, Vec<Vec<u8>>) {
        let output = match run_program(&delegate.program, args, &self.repo, RUN_FOR) {
            Ok(output) => output,
            Err(error) => return (DelegationResult::failed(error), Vec::new()),
        };
        let root = delegate.root(self.lookup, &self.home);
        let (files, contents) = collect(delegate, &root, &output.stdout);
        let result = DelegationResult {
            exit: output.exit,
            stdout: output.stdout,
            stderr: output.stderr,
            error: output.timed_out.then(|| {
                format!(
                    "the command ran for {} seconds and was killed",
                    RUN_FOR.as_secs()
                )
            }),
            files,
            machine: String::new(),
        };
        (result, contents)
    }
}

/// What a program printed and how it ended.
pub struct Output {
    pub exit: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// Runs `program` followed by `args` in `cwd` with no input, keeping the first
/// [`MAX_OUTPUT_BYTES`] of each stream, and kills it after `limit`.
pub fn run_program(
    program: &[String],
    args: &[String],
    cwd: &Path,
    limit: Duration,
) -> std::result::Result<Output, String> {
    let (first, rest) = program
        .split_first()
        .ok_or("the delegate names no program")?;
    let mut child = Command::new(first)
        .args(rest)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start `{first}`: {error}"))?;
    let read = |stream: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            if let Some(mut stream) = stream {
                let _ = stream
                    .by_ref()
                    .take(MAX_OUTPUT_BYTES as u64)
                    .read_to_end(&mut kept);
                // The rest is read and dropped, so the program never blocks on a full pipe.
                let _ = std::io::copy(&mut stream, &mut std::io::sink());
            }
            String::from_utf8_lossy(&kept).into_owned()
        })
    };
    let stdout = read(child.stdout.take().map(|s| Box::new(s) as _));
    let stderr = read(child.stderr.take().map(|s| Box::new(s) as _));
    let deadline = Instant::now() + limit;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break None,
        }
    };
    Ok(Output {
        exit: status.and_then(|status| status.code()),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
        timed_out,
    })
}

/// The files `stdout` names by absolute path that are inside `root` and of a kind the delegate
/// sends, each once, up to [`MAX_FILES`] and [`MAX_RESULT_BYTES`] in all, with their bytes.
pub fn collect(
    delegate: &Delegate,
    root: &Path,
    stdout: &str,
) -> (Vec<DelegationFile>, Vec<Vec<u8>>) {
    let (mut files, mut contents) = (Vec::new(), Vec::new());
    let Ok(root) = ignite_os::paths::canonicalize(root) else {
        return (files, contents);
    };
    let mut total = stdout.len() as u64;
    let words = stdout.split_whitespace().map(|word| {
        word.trim_start_matches(['(', '"', '\''])
            .trim_end_matches([')', '"', '\'', ':', ',', ';', '.'])
    });
    for printed in words {
        if files.len() >= MAX_FILES {
            break;
        }
        let path = Path::new(printed);
        if !path.is_absolute()
            || !delegate.sends(printed)
            || files.iter().any(|f: &DelegationFile| f.printed == printed)
        {
            continue;
        }
        let Ok(real) = ignite_os::paths::canonicalize(path) else {
            continue;
        };
        let Some(relative) = relative_under(&root, &real) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&real) else {
            continue;
        };
        if total + bytes.len() as u64 > MAX_RESULT_BYTES - 64 * 1024 {
            continue;
        }
        total += bytes.len() as u64;
        files.push(DelegationFile {
            path: relative,
            printed: printed.to_owned(),
            bytes: bytes.len() as u64,
        });
        contents.push(bytes);
    }
    (files, contents)
}

/// `path` under `root`, both canonical, as parts joined by `/`; `None` when it is not inside.
fn relative_under(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = rest.components().map(|c| c.as_os_str().to_str()).collect();
    let relative = parts?.join("/");
    is_relative_file(&relative).then_some(relative)
}

#[cfg(test)]
#[path = "delegate_tests.rs"]
mod tests;
