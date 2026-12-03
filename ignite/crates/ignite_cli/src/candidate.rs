//! `ignite candidate`: the arguments of the verb, and its two subcommands that talk to the hub
//! directly, so they work while the daemon is down.
//!
//! - `ignite candidate <commit>` goes to the daemon, which runs the checks
//!   (`ignite_daemon::candidate`).
//! - `ignite candidate status <commit>` prints the stored verdict of each platform the fleet
//!   runs, or "not run", and exits 0 only if this machine's platform passed there.
//! - `ignite candidate size <commit> --platform <p> <file>` sends a release build's size report
//!   to the hub, which keeps it beside that commit and platform's verdict. It needs the
//!   machine's write token.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use serde_json::json;

use ignite_core::config::{Config, Os};
use ignite_core::ids::Commit;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_core::protocol::hub::{
    CandidateRecord, CandidateRecords, CandidateSize, CandidateSizeReport,
};

use crate::client::session_from_env;
use crate::ticket::Hub;
use crate::ticket::http::{Failure, Result, find_config, usage};

/// `ignite candidate`: a commit to run, or a subcommand.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct CandidateArgs {
    #[command(subcommand)]
    pub command: Option<CandidateCommand>,
    /// A commit ID, or a branch of the remote.
    pub commit: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum CandidateCommand {
    /// Print each platform's stored verdict at a commit; exit 0 only if this machine's
    /// platform passed.
    Status {
        /// The full commit ID.
        commit: String,
    },
    /// Send a release build's size report to the hub.
    Size {
        /// The full commit ID that was built.
        commit: String,
        /// The platform it was built for: `macos`, `windows` or `linux`, optionally followed
        /// by `-<architecture>`, such as `macos-arm64`.
        #[arg(long, value_parser = parse_platform)]
        platform: Os,
        /// The JSON size report: `{"files": [{"path", "raw", "compressed", "group"?}]}`.
        file: PathBuf,
    },
}

fn parse_platform(text: &str) -> std::result::Result<Os, String> {
    let name = text.split('-').next().unwrap_or_default();
    serde_json::from_value(json!(name))
        .map_err(|_| format!("`{text}` is not a platform: use macos, windows or linux"))
}

/// Runs a subcommand against the hub named by the nearest `ignite.toml`.
pub fn run(command: &CandidateCommand) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    let actor = session_from_env(env).map_or_else(|| "ignite".to_owned(), |s| s.to_string());
    let cwd = std::env::current_dir().unwrap_or_default();
    let platforms = fleet_platforms(&cwd);
    Hub::load(&cwd, actor, env)
        .and_then(|hub| execute(&hub, command, &platforms, Os::current()))
        .unwrap_or_else(Failure::into_reply)
}

/// The platforms of the machines `ignite.toml` declares, which `status` reports on.
fn fleet_platforms(cwd: &Path) -> Vec<Os> {
    let Ok((file, text)) = find_config(cwd) else {
        return Vec::new();
    };
    let Ok(config) = Config::parse(&file.display().to_string(), &text) else {
        return Vec::new();
    };
    let mut platforms: Vec<Os> = config.machine.values().filter_map(|m| m.os).collect();
    platforms.sort();
    platforms.dedup();
    platforms
}

/// Runs a subcommand. `status` reports on `platforms` and on any other platform with a
/// verdict, and judges by `here`, this machine's platform.
pub fn execute(
    hub: &Hub,
    command: &CandidateCommand,
    platforms: &[Os],
    here: Option<Os>,
) -> Result<Reply> {
    match command {
        CandidateCommand::Status { commit } => {
            let commit = Commit::new(commit).map_err(usage)?;
            let value = hub
                .get(&["candidates"], &[("commit", commit.to_string())])?
                .json()?;
            let records: CandidateRecords = serde_json::from_value(value.clone()).map_err(usage)?;
            let here = here.ok_or_else(|| usage("Ignite does not know this machine's platform"))?;
            Ok(status(&commit, &records.records, platforms, here, value))
        }
        CandidateCommand::Size {
            commit,
            platform,
            file,
        } => {
            let commit = Commit::new(commit).map_err(usage)?;
            let text = std::fs::read_to_string(file)
                .map_err(|e| usage(format!("cannot read {}: {e}", file.display())))?;
            let report: CandidateSizeReport = serde_json::from_str(&text)
                .map_err(|e| usage(format!("{} is not a size report: {e}", file.display())))?;
            let (raw, compressed) = report.totals();
            let files = report.files.len();
            let size = CandidateSize {
                commit,
                platform: *platform,
                report,
            };
            let body = serde_json::to_value(&size).map_err(usage)?;
            // Storing the same report twice is the same as storing it once.
            let value = hub.post(&["candidates", "size"], &body, true)?.json()?;
            Ok(Reply {
                exit: Exit::Success,
                text: format!(
                    "stored   size of {} on {platform}: {files} files, {raw} bytes, \
                     {compressed} compressed",
                    size.commit
                ),
                json: Some(value),
                handle: None,
            })
        }
    }
}

/// The `status` reply: each platform's verdict or "not run", exit 0 only if `here` passed.
fn status(
    commit: &Commit,
    records: &[CandidateRecord],
    platforms: &[Os],
    here: Os,
    json: serde_json::Value,
) -> Reply {
    let mut shown: Vec<Os> = platforms.to_vec();
    shown.extend(records.iter().map(|record| record.verdict.platform));
    shown.push(here);
    shown.sort();
    shown.dedup();
    let mut text = String::new();
    for platform in shown {
        if !text.is_empty() {
            text.push('\n');
        }
        let Some(record) = records.iter().find(|r| r.verdict.platform == platform) else {
            let _ = write!(text, "candidate {commit} on {platform}: not run");
            continue;
        };
        text.push_str(&record.verdict.render());
        if let Some(size) = &record.size {
            let (raw, compressed) = size.totals();
            let _ = write!(
                text,
                "\nsize     {} files, {raw} bytes, {compressed} compressed",
                size.files.len()
            );
        }
    }
    let passed = records.iter().any(|record| {
        record.verdict.platform == here
            && record.verdict.outcome == ignite_core::protocol::hub::CandidateOutcome::Pass
    });
    Reply {
        exit: if passed {
            Exit::Success
        } else {
            Exit::CheckFailed
        },
        text,
        json: Some(json),
        handle: None,
    }
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;
