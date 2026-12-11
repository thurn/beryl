//! What the extractor reads from the repository checkout: the delivery branch's commit in force
//! at a moment, the configuration files at that commit, and the subjects and files of the
//! commits that landed in the window.
//!
//! The branch is the `[repository] staging` of the checkout's own configuration file, and the
//! checks directory is the `[repository] checks` of the configuration at each commit, so that
//! the crate names no branch or directory of any repository.

use std::collections::BTreeMap;
use std::path::Path;

use ignite_core::config::Config;
use ignite_core::time::Timestamp;

use crate::snapshot::{Manifest, SnapshotError};

use super::classify::Landed;

/// Ignite's configuration file, at the root of every repository Ignite works on.
pub const CONFIG_FILE: &str = "ignite.toml";

fn git(repo: &Path, args: &[&str]) -> Result<String, SnapshotError> {
    ignite_git::run(repo, args).map_err(|e| SnapshotError(format!("git: {e}")))
}

/// The delivery branch named by the checkout's configuration file.
pub fn branch(repo: &Path) -> Result<String, SnapshotError> {
    let path = repo.join(CONFIG_FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| SnapshotError(format!("{}: {e}", path.display())))?;
    let config = Config::parse(CONFIG_FILE, &text).map_err(|e| SnapshotError(e.to_string()))?;
    Ok(config.repository.staging)
}

/// The last commit on `branch` made before `at`.
pub fn commit_at(repo: &Path, branch: &str, at: Timestamp) -> Result<String, SnapshotError> {
    let before = format!("--before={at}");
    let sha = git(repo, &["log", "-1", "--format=%H", &before, branch])?;
    let sha = sha.trim();
    if sha.is_empty() {
        return Err(SnapshotError(format!("{branch} has no commit before {at}")));
    }
    Ok(sha.to_owned())
}

fn show(repo: &Path, commit: &str, path: &str) -> Result<Option<String>, SnapshotError> {
    let commit = commit
        .parse()
        .map_err(|e| SnapshotError(format!("commit {commit}: {e:?}")))?;
    ignite_git::changed::blob(repo, &commit, path).map_err(|e| SnapshotError(format!("git: {e}")))
}

/// The configuration file and every check manifest at `commit`, with the configuration parsed.
pub fn manifests(
    repo: &Path,
    commit: &str,
    moment: &str,
) -> Result<(Vec<Manifest>, Config), SnapshotError> {
    let text = show(repo, commit, CONFIG_FILE)?
        .ok_or_else(|| SnapshotError(format!("{commit} has no {CONFIG_FILE}")))?;
    let config = Config::parse(CONFIG_FILE, &text).map_err(|e| SnapshotError(e.to_string()))?;
    let row = |path: &str, text: String| Manifest {
        moment: moment.to_owned(),
        commit_sha: commit.to_owned(),
        path: path.to_owned(),
        text,
    };
    let mut rows = vec![row(CONFIG_FILE, text)];
    let dir = config
        .repository
        .checks
        .to_string_lossy()
        .replace('\\', "/");
    let listing = git(
        repo,
        &["ls-tree", "--name-only", commit, &format!("{dir}/")],
    )?;
    for path in listing
        .lines()
        .filter(|p| Path::new(p).extension().is_some_and(|e| e == "toml"))
    {
        if let Some(text) = show(repo, commit, path)? {
            rows.push(row(path, text));
        }
    }
    Ok((rows, config))
}

/// The subject and files of every commit on `branch` committed from `since` to `until`.
pub fn landed(
    repo: &Path,
    branch: &str,
    since: Timestamp,
    until: Timestamp,
) -> Result<BTreeMap<String, Landed>, SnapshotError> {
    let out = git(
        repo,
        &[
            "log",
            "--no-renames",
            "--format=%x1e%H%x1f%s",
            "--name-only",
            &format!("--since={since}"),
            &format!("--until={until}"),
            branch,
        ],
    )?;
    let mut commits = BTreeMap::new();
    for entry in out.split('\u{1e}').filter(|e| !e.trim().is_empty()) {
        let mut lines = entry.lines();
        let Some((sha, subject)) = lines.next().and_then(|l| l.split_once('\u{1f}')) else {
            continue;
        };
        let files = lines
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        commits.insert(
            sha.to_owned(),
            Landed {
                subject: subject.to_owned(),
                files,
            },
        );
    }
    Ok(commits)
}
