//! `ignite artifact put` and `ignite artifact list`: the hub's public build artifacts (see
//! `ignite_core::protocol::artifacts`). An upload needs the machine's write token and goes to
//! `[hub] url`, the private listener; anyone can download an artifact from `[hub] public_url`.

use std::path::PathBuf;

use clap::Subcommand;
use serde_json::json;

use ignite_core::protocol::artifacts::{ArtifactList, artifact_kind};
use ignite_core::protocol::attachments::size_text;
use ignite_core::protocol::client::{Exit, Reply};

use crate::client::session_from_env;
use crate::ticket::Hub;
use crate::ticket::http::{Failure, Result, usage};

#[derive(Debug, Subcommand)]
pub enum ArtifactCommand {
    /// Upload a file as an artifact, replacing one of the same name.
    Put {
        file: PathBuf,
        /// The name to store it under, `<kind>-<key>.tar.zst` or `.tar.gz`, such as
        /// `oracles-3f9a2c.tar.zst`; the file's own name by default.
        #[arg(long)]
        name: Option<String>,
    },
    /// List the stored artifacts.
    List,
}

pub fn run(command: &ArtifactCommand) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    let actor = session_from_env(env).map_or_else(|| "ignite".to_owned(), |s| s.to_string());
    let cwd = std::env::current_dir().unwrap_or_default();
    Hub::load(&cwd, actor, env)
        .and_then(|hub| execute(&hub, command))
        .unwrap_or_else(Failure::into_reply)
}

fn execute(hub: &Hub, command: &ArtifactCommand) -> Result<Reply> {
    match command {
        ArtifactCommand::Put { file, name } => {
            let name = match name {
                Some(name) => name.clone(),
                None => file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .ok_or_else(|| usage(format!("{} names no file", file.display())))?,
            };
            if artifact_kind(&name).is_none() {
                return Err(usage(format!(
                    "{name} is not an artifact name: <kind>-<key>.tar.zst or .tar.gz, the kind \
                     lowercase letters, digits and hyphens, the key letters and digits"
                )));
            }
            check_room(hub, &name, file)?;
            let value = hub.put_file(&["artifacts", &name], file)?.json()?;
            let bytes = value["bytes"].as_u64().unwrap_or_default();
            Ok(Reply {
                exit: Exit::Success,
                text: format!("uploaded  {name} ({})", size_text(bytes)),
                json: Some(value),
                handle: None,
            })
        }
        ArtifactCommand::List => {
            let value = hub.get(&["artifacts"], &[])?.json()?;
            let list: ArtifactList = serde_json::from_value(value.clone()).map_err(usage)?;
            Ok(Reply {
                exit: Exit::Success,
                text: list_text(&list),
                json: Some(json!(value)),
                handle: None,
            })
        }
    }
}

/// Refuses a file the hub would refuse for its size before sending any of it. The hub answers
/// such an upload at once and closes the connection, which a client still sending gigabytes
/// sees only as a broken connection, not as the hub's reason.
fn check_room(hub: &Hub, name: &str, file: &std::path::Path) -> Result<()> {
    let bytes = std::fs::metadata(file)
        .map_err(|e| usage(format!("{}: {e}", file.display())))?
        .len();
    let list: ArtifactList =
        serde_json::from_value(hub.get(&["artifacts"], &[])?.json()?).map_err(usage)?;
    let others: u64 = list
        .artifacts
        .iter()
        .filter(|artifact| artifact.name != name)
        .map(|artifact| artifact.bytes)
        .sum();
    if others.saturating_add(bytes) > list.budget_bytes {
        return Err(usage(format!(
            "artifact storage is full: {name} is {}, the other artifacts total {} and the budget \
             (`[hub] artifact_budget_gb`) is {}",
            size_text(bytes),
            size_text(others),
            size_text(list.budget_bytes)
        )));
    }
    Ok(())
}

fn list_text(list: &ArtifactList) -> String {
    let total: u64 = list.artifacts.iter().map(|a| a.bytes).sum();
    let mut lines: Vec<String> = list
        .artifacts
        .iter()
        .map(|a| format!("  {}  {}  {}", a.name, size_text(a.bytes), a.modified))
        .collect();
    lines.insert(
        0,
        format!(
            "{} artifacts, {} of a budget of {}",
            list.artifacts.len(),
            size_text(total),
            size_text(list.budget_bytes)
        ),
    );
    lines.join("\n")
}
