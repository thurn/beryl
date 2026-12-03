//! Keeping a cloud session's `ignite` as new as Ignite's source on the release branch.
//!
//! The container's setup snapshot can be a week old, and so can the `ignite` it built. The
//! setup installs that executable in an executable store, `$HOME/.ignite/bin/<commit>/ignite`,
//! linked from a folder on `PATH`, so [`ExecutableStore::version_of`] names the commit it was
//! built from. When the newest commit that changed Ignite's source (`ignite/`) on the remote's
//! release branch is not in that commit's history, `ignite start` builds the release branch's
//! `ignite` first, stores it beside the old one, points the link on `PATH` at it, and runs the
//! start again with it.

use std::path::{Path, PathBuf};

use ignite_core::ids::Commit;
use ignite_core::refname;
use ignite_core::traits::{Error, Result};

use crate::update::{Builder, CheckoutBuilder, ExecutableStore};

/// Ignite's own workspace in the repository, as the release builder builds it.
const IGNITE_SOURCE: &str = "ignite/";

/// What a cloud session's executable is, against the release branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    /// It holds every change to Ignite's source on the release branch.
    Current,
    /// Its commit is unknown: it is not in an executable store, as in a test.
    Unknown,
    /// The release branch changed Ignite's source at `newest` since; `master` is the release
    /// branch's tip, which a rebuild builds.
    Behind { newest: Commit, master: Commit },
}

/// Fetches the remote's `release` ref into its tracking ref, which [`compare`] reads. A clone
/// fetches only branches, and the release ref is usually outside `refs/heads/` (such as
/// `refs/ignite/release`), so without this a container never has it to compare with.
pub fn fetch_release(repo: &Path, remote: &str, release: &str) -> Result<()> {
    let refspec = format!(
        "+{}:{}",
        refname::remote_ref(release),
        refname::tracking_ref(remote, release)
    );
    git(repo, &["fetch", "--quiet", "--no-tags", remote, &refspec]).map(|_| ())
}

/// Fetches the whole history when `repo` is a shallow clone, as a cloud container's checkout
/// is. Leasing a tree for a ticket with saved work runs `git log` from the staging tip back to
/// the saved commits, and [`compare`] asks for the last commit that changed Ignite's source;
/// both fail or answer wrongly when the commits they walk were never fetched. A full clone
/// is left alone.
pub fn unshallow(repo: &Path, remote: &str) -> Result<bool> {
    if git(repo, &["rev-parse", "--is-shallow-repository"])?.trim() != "true" {
        return Ok(false);
    }
    git(
        repo,
        &["fetch", "--quiet", "--no-tags", "--unshallow", remote],
    )?;
    Ok(true)
}

/// Compares `own`, the commit the running executable was built from, with the remote's
/// `release` branch as the checkout `repo` last fetched it.
pub fn compare(repo: &Path, remote: &str, release: &str, own: Option<&Commit>) -> Result<Version> {
    let Some(own) = own else {
        return Ok(Version::Unknown);
    };
    let tracking = refname::tracking_ref(remote, release);
    let newest = git(
        repo,
        &["log", "-1", "--format=%H", &tracking, "--", IGNITE_SOURCE],
    )?;
    let Ok(newest) = Commit::new(newest.trim()) else {
        return Ok(Version::Current);
    };
    if newest == *own || ignite_git::refs::is_ancestor(repo, &newest, own).unwrap_or(false) {
        return Ok(Version::Current);
    }
    let master = Commit::new(git(repo, &["rev-parse", &tracking])?.trim())
        .map_err(|error| Error::Invalid(error.to_string()))?;
    Ok(Version::Behind { newest, master })
}

/// Builds `ignite` at `master` in a worktree under `work`, stores it in the executable store
/// that holds `own` (the running executable), and returns the stored executable.
pub fn rebuild(repo: &Path, own: &Path, master: &Commit, work: &Path) -> Result<PathBuf> {
    let store = store_of(own)?;
    if store.path(master).is_file() {
        return Ok(store.path(master));
    }
    let tree = work.join(format!("cloud-{master}"));
    if !tree.join(".git").exists() {
        std::fs::create_dir_all(work)?;
        git(
            repo,
            &[
                "worktree",
                "add",
                "--detach",
                &tree.to_string_lossy(),
                master.as_str(),
            ],
        )?;
    }
    let built = CheckoutBuilder { repo: tree }.build(master)?;
    Ok(store.store(master, &built)?)
}

/// Points every link on `path` (a `PATH` value) named `ignite` that leads to `own` at `new`
/// instead, as the setup linked it.
pub fn relink(path: &std::ffi::OsStr, own: &Path, new: &Path) -> Result<Vec<PathBuf>> {
    let own = ignite_os::paths::canonicalize(own).unwrap_or_else(|_| own.to_path_buf());
    let mut moved = Vec::new();
    for dir in std::env::split_paths(path) {
        let link = dir.join(format!("ignite{}", std::env::consts::EXE_SUFFIX));
        let is_link = std::fs::symlink_metadata(&link).is_ok_and(|meta| meta.is_symlink());
        if !is_link || ignite_os::paths::canonicalize(&link).ok().as_deref() != Some(&own) {
            continue;
        }
        replace_link(&dir, &link, new)
            .map_err(|e| Error::Io(format!("{}: {e}", link.display())))?;
        moved.push(link);
    }
    Ok(moved)
}

/// Points the symbolic link `link` in `dir` at `target`, replacing it in one step.
#[cfg(unix)]
fn replace_link(dir: &Path, link: &Path, target: &Path) -> std::io::Result<()> {
    let partial = dir.join(format!("ignite.partial-{}", std::process::id()));
    let _ = std::fs::remove_file(&partial);
    std::os::unix::fs::symlink(target, &partial)?;
    std::fs::rename(&partial, link)
}

/// A cloud container runs Linux; elsewhere no setup linked `ignite`, so nothing is relinked.
#[cfg(not(unix))]
fn replace_link(_dir: &Path, _link: &Path, _target: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The executable store `own` is in: the folder above its commit's folder.
fn store_of(own: &Path) -> Result<ExecutableStore> {
    let real = ignite_os::paths::canonicalize(own).unwrap_or_else(|_| own.to_path_buf());
    real.parent()
        .and_then(Path::parent)
        .map(ExecutableStore::new)
        .ok_or_else(|| Error::Invalid(format!("{} is in no executable store", own.display())))
}

fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let out = std::process::Command::new("git")
        .current_dir(repo)
        .args(args)
        // A fetch that needs credentials fails instead of waiting for someone to type them.
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| Error::Io(format!("cannot run git: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(Error::Invalid(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

#[cfg(test)]
#[path = "cloud_version_tests.rs"]
mod tests;
