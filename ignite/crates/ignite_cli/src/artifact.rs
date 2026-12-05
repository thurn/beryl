//! `ignite artifact put` and `ignite artifact list`: the hub's public build artifacts (see
//! `ignite_core::protocol::artifacts`). An upload needs the machine's write token and goes to
//! `[hub] url`, the private listener; anyone can download an artifact from `[hub] public_url`.

use std::path::PathBuf;

use clap::Subcommand;
use serde_json::json;

use ignite_core::protocol::artifacts::{Artifact, ArtifactList, artifact_kind, filesystem_full};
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
    check_capacity(&list, name, bytes)
}

fn check_capacity(list: &ArtifactList, name: &str, bytes: u64) -> Result<()> {
    let others = others_total(list, name);
    if others.saturating_add(bytes) > list.budget_bytes {
        return Err(usage(format!(
            "artifact storage is full: {name} is {}, the other artifacts total {} and the budget \
             (`[hub] artifact_budget_gb`) is {}",
            size_text(bytes),
            size_text(others),
            size_text(list.budget_bytes)
        )));
    }
    if let Some(available) = list.available_bytes.filter(|&available| bytes > available) {
        return Err(usage(format!(
            "{name}: {}",
            filesystem_full(bytes, available)
        )));
    }
    Ok(())
}

/// What the other stored artifacts count against the budget for an upload of `name`. The hub
/// deletes the oldest artifacts of the upload's kind past `keep - 1` once it stores the upload
/// (`[hub] artifact_keep`), so it leaves them out, and so does this.
fn others_total(list: &ArtifactList, name: &str) -> u64 {
    let kind = artifact_kind(name);
    let mut same: Vec<&Artifact> = list
        .artifacts
        .iter()
        .filter(|a| a.name != name && artifact_kind(&a.name) == kind)
        .collect();
    same.sort_by(|a, b| (b.modified, &b.name).cmp(&(a.modified, &a.name)));
    let kept = match kind.and_then(|kind| list.keep.get(kind)) {
        Some(keep) => (*keep as usize).saturating_sub(1),
        None => same.len(),
    };
    let replaced: Vec<&str> = same.iter().skip(kept).map(|a| a.name.as_str()).collect();
    list.artifacts
        .iter()
        .filter(|a| a.name != name && !replaced.contains(&a.name.as_str()))
        .map(|a| a.bytes)
        .sum()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn artifact(name: &str, bytes: u64, minute: u64) -> Artifact {
        Artifact {
            name: name.to_owned(),
            bytes,
            modified: ignite_core::time::Timestamp::from_millis(minute as i64 * 60_000),
        }
    }

    #[test]
    fn room_check_leaves_out_what_the_keep_rule_replaces() {
        let list = ArtifactList {
            artifacts: vec![
                artifact("cloud-target-a.tar.zst", 4, 1),
                artifact("cloud-target-b.tar.zst", 4, 2),
                artifact("oracles-z.tar.zst", 1, 0),
            ],
            budget_bytes: 10,
            available_bytes: None,
            keep: BTreeMap::from([("cloud-target".to_owned(), 2)]),
        };
        // `a` goes once `c` is stored, so only `b` and the oracles pack count.
        assert_eq!(others_total(&list, "cloud-target-c.tar.zst"), 5);
        // A kind without a keep rule counts every other artifact.
        assert_eq!(others_total(&list, "oracles-y.tar.zst"), 9);
        // An older hub omits filesystem capacity. With capacity reported, the same
        // upload needs five free bytes before the old pack can be removed.
        check_capacity(&list, "cloud-target-c.tar.zst", 5).unwrap();
        let tight = ArtifactList {
            available_bytes: Some(4),
            ..list
        };
        let error = check_capacity(&tight, "cloud-target-c.tar.zst", 5).unwrap_err();
        assert!(error.message.contains("artifact filesystem is full"));
        assert!(error.message.contains("needs at least 5 B"));
        assert!(error.message.contains("4 B available"));
        check_capacity(&tight, "cloud-target-c.tar.zst", 4).unwrap();
    }
}
