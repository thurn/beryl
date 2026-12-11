//! Which files are Ignite's own released source: the files the released executable is built
//! from. A landing that changes one judges the release and may move the release ref, which
//! daemons build their executable from (see `land/release.rs` in `ignite_daemon`), and dispatch
//! makes a ticket that changes one need the capability `[capabilities] release-source` names,
//! because only a fleet machine may push the release ref (see [`crate::needs`]). Both ask
//! [`ignite_change`], so the two cannot disagree about a file.
//!
//! The release is built with `cargo build -p ignite_cli`, so the executable holds the crates in
//! [`RELEASED_CRATES`] and the workspace's own files (its `Cargo.toml`, `Cargo.lock` and tool
//! settings), which lie directly in Ignite's source directory. Nothing else under that
//! directory reaches the executable:
//!
//! - a workspace crate that `ignite_cli` does not depend on, such as a simulator with a binary
//!   of its own, which the release build never compiles;
//! - a subdirectory outside `crates/`, such as data files a separate tool reads;
//! - the repository's check manifests (`repository.checks` in `ignite.toml`), which each verb
//!   process reads from the main checkout when it starts. They are excluded even when their
//!   directory is configured somewhere the two rules above would count.
//!
//! On 2026-12-10 at 16:50 PT, 21 of the open tasks could never go to a cloud session only
//! because they named such a file: `[capabilities.paths]` mapped all of `ignite/**` to `fleet`,
//! including the check manifests and a simulator crate outside the executable.

/// The directory of Ignite's own source in the repository: the Cargo workspace the release is
/// built from.
pub const SOURCE: &str = "ignite";

/// The crates of the released executable, as directories under the workspace's `crates/`: the
/// `ignite_cli` package that holds the `ignite` binary and every workspace crate it depends on.
/// A test compares this with the packages' manifests, so a new dependency of the executable
/// cannot be left off.
pub const RELEASED_CRATES: &[&str] = &[
    "ignite_cli",
    "ignite_core",
    "ignite_daemon",
    "ignite_git",
    "ignite_hub",
    "ignite_os",
    "ignite_store",
];

/// Where Ignite's source and the repository's check manifests live, as directories relative to
/// the repository.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    /// Ignite's source directory, [`SOURCE`].
    pub source: &'a str,
    /// The check manifests' directory, `repository.checks` in `ignite.toml`. It may lie inside
    /// `source`, and then its files are still not Ignite's source. Empty when not known, as in
    /// dispatch, which is the same as long as the manifests lie outside every released crate.
    pub checks: &'a str,
}

impl<'a> Source<'a> {
    /// Ignite's source directory, [`SOURCE`], with the manifests in `checks`.
    pub fn ignite(checks: &'a str) -> Source<'a> {
        Source {
            source: SOURCE,
            checks,
        }
    }
}

/// `path` relative to `dir`, when `path` lies under the directory `dir`.
pub fn inside<'p>(dir: &str, path: &'p str) -> Option<&'p str> {
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() {
        return None;
    }
    path.strip_prefix(dir)?.strip_prefix('/')
}

/// Whether `path`, relative to the repository, is part of Ignite's released source: a file
/// directly in the source directory, or one in a crate of [`RELEASED_CRATES`], and not under the
/// check manifests' directory. A landing that changes such a file judges the release.
pub fn ignite_change(at: Source<'_>, path: &str) -> bool {
    let Some(within) = inside(at.source, path) else {
        return false;
    };
    if inside(at.checks, path).is_some() {
        return false;
    }
    match within.split_once('/') {
        None => true,
        Some(("crates", rest)) => rest
            .split_once('/')
            .is_some_and(|(name, _)| RELEASED_CRATES.contains(&name)),
        Some(_) => false,
    }
}

#[cfg(test)]
#[path = "release_source_tests.rs"]
mod tests;
