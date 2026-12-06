//! `ignite manifest lint`: checks that every input pattern in the check manifests matches a
//! tracked file, that every `crate:` names a workspace package, and that some machine in
//! `ignite.toml` runs each family on each platform it must pass on. It runs locally, without
//! the daemon or the hub.

use std::path::Path;
use std::process::Command;

use ignite_core::config::Config;
use ignite_core::inputs::{self, CrateGraph};
use ignite_core::manifest::Manifest;
use ignite_core::protocol::client::{Exit, Reply};

use crate::args::ManifestCommand;

/// The configuration file at the checkout's root.
pub(crate) const CONFIG_FILE: &str = "ignite.toml";

pub fn run(command: &ManifestCommand, dir: &Path) -> Reply {
    match command {
        ManifestCommand::Lint => {
            lint(dir).unwrap_or_else(|message| Reply::text(Exit::Usage, message))
        }
    }
}

fn lint(dir: &Path) -> Result<Reply, String> {
    let root = ignite_git::tracked::toplevel(dir).map_err(|e| e.to_string())?;
    let config_path = root.join(CONFIG_FILE);
    let text = std::fs::read_to_string(&config_path)
        .map_err(|e| format!("{}: {e}", config_path.display()))?;
    let config = Config::parse(CONFIG_FILE, &text).map_err(|e| e.to_string())?;
    let manifest = read_manifest(&root.join(&config.repository.checks))?;
    let tracked = ignite_git::tracked::files(&root).map_err(|e| e.to_string())?;
    let graph = crate_graph(&root, &tracked)?;
    let findings = inputs::lint(&manifest, &graph, &tracked);
    let mut lines: Vec<String> = findings.iter().map(ToString::to_string).collect();
    // Tip verification waits for a pass on every platform a family names, so a family that no
    // declared machine runs on one of them keeps `master` from ever moving.
    lines.extend(
        config
            .unrunnable_families(&manifest)
            .into_iter()
            .map(|(family, os)| match os {
                Some(os) => format!(
                    "family {family} must pass on {os}, but no {os} machine in {CONFIG_FILE} \
                     lists it in `families`",
                    os = os.as_str()
                ),
                None => format!("family {family}: no machine in {CONFIG_FILE} runs it"),
            }),
    );
    // A cloud skip leaves a family's checks to tip verification after the landing, so each
    // one must name a family a container could otherwise run, and say why it cannot.
    lines.extend(
        config
            .unjustified_cloud_skips(&manifest)
            .into_iter()
            .map(|(family, problem)| format!("[pool.cloud] skips: {family} {problem}")),
    );
    lines.extend(
        config
            .unmatched_cloud_refusals(&tracked)
            .into_iter()
            .map(|pattern| format!("[pool.cloud] refuse_paths: {pattern} matches no file")),
    );
    let json = serde_json::json!({ "findings": lines });
    let (exit, text) = if lines.is_empty() {
        (
            Exit::Success,
            "every input pattern matches and every family has a machine".to_owned(),
        )
    } else {
        (Exit::Usage, lines.join("\n"))
    };
    let mut reply = Reply::text(exit, text);
    reply.json = Some(json);
    Ok(reply)
}

/// Every `*.toml` file in the manifest directory, in name order.
pub(crate) fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    let mut files = Vec::new();
    for path in paths {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        files.push((path, text));
    }
    Manifest::from_files(&files).map_err(|e| e.to_string())
}

/// The packages of every Cargo workspace in the checkout: each tracked lock file marks one.
/// `cargo metadata` runs in the lock file's directory, so Cargo finds the workspace's root
/// manifest there or in a parent directory (when `resolver.lockfile-path` in that directory's
/// Cargo configuration keeps the lock file below the root), and that directory becomes the
/// workspace's home.
pub(crate) fn crate_graph(root: &Path, tracked: &[String]) -> Result<CrateGraph, String> {
    let mut graph = CrateGraph::default();
    let root_text = root.to_string_lossy();
    for lock in tracked
        .iter()
        .filter(|p| p.rsplit('/').next() == Some("Cargo.lock"))
    {
        let home = lock.rsplit_once('/').map_or("", |(dir, _)| dir);
        let dir = root.join(home);
        let output = Command::new("cargo")
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .current_dir(&dir)
            .output()
            .map_err(|e| format!("cargo metadata: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "cargo metadata in {}: {}",
                dir.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let json = String::from_utf8_lossy(&output.stdout);
        graph
            .add_workspace_at(&json, &root_text, Some(home))
            .map_err(|e| e.to_string())?;
    }
    Ok(graph)
}
