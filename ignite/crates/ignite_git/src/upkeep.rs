//! Keeps the shared object store of the main checkout compact.
//!
//! Every tree Ignite leases is a linked worktree of the main checkout, so all of them write
//! their objects into its one object store. Each fetch, commit and replay adds a small pack or
//! loose objects. Git's automatic maintenance would normally fold these together, but
//! [`crate::cmd::git`] turns it off for Ignite's own commands, because an automatic repack once
//! held a fetch open and stopped the main checkout from updating. Without a separate pass the
//! store grew to hundreds of packs and a hundred thousand loose objects, and a commit graph
//! days out of date, which made every history walk and object lookup slow.
//!
//! [`run`] is that separate pass. The daemon calls it from a loop of its own, so a repack never
//! holds up the daemon's other work.

use std::path::Path;

use ignite_core::traits::Result;

use crate::cmd;

/// The number of loose objects above which [`run`] repacks. This is Git's own default for
/// `gc.auto`, given explicitly because a checkout may have set `gc.auto=0` to stop Git from
/// repacking in the foreground of an ordinary command.
pub const LOOSE_LIMIT: u64 = 6700;
/// The number of packs above which [`run`] repacks them into one. This is Git's default for
/// `gc.autoPackLimit`, given explicitly for the same reason as [`LOOSE_LIMIT`].
pub const PACK_LIMIT: u64 = 50;

/// How many loose objects and packs the object store holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Objects {
    pub loose: u64,
    pub packs: u64,
}

impl Objects {
    /// Whether the store holds more than a pass of [`run`] would leave.
    pub fn over_limits(&self) -> bool {
        self.loose > LOOSE_LIMIT || self.packs > PACK_LIMIT
    }
}

/// Runs `git maintenance run --auto` with its `gc` and `commit-graph` tasks in `repo`.
///
/// With `--auto`, each task runs only when it has something to do: `gc` when the store holds
/// more than [`LOOSE_LIMIT`] loose objects or [`PACK_LIMIT`] packs, and `commit-graph` when
/// enough new commits are missing from the graph. A pass with nothing to do returns in well
/// under a second. `gc` writes unreachable objects into a cruft pack rather than leaving them
/// loose, and it keeps them for its usual two weeks, so objects that a tree has written but not
/// yet referenced survive.
///
/// `gc.autoDetach=false` keeps the repack in this process, so the pass ends when the work does.
/// `pack.threads=2` keeps a full repack from taking every core: the pass runs outside the
/// scheduler that grants cores to checks.
pub fn run(repo: &Path) -> Result<()> {
    let loose = format!("gc.auto={LOOSE_LIMIT}");
    let packs = format!("gc.autoPackLimit={PACK_LIMIT}");
    cmd::run(
        repo,
        [
            "-c",
            loose.as_str(),
            "-c",
            packs.as_str(),
            "-c",
            "gc.autoDetach=false",
            "-c",
            "pack.threads=2",
            "maintenance",
            "run",
            "--auto",
            "--quiet",
            "--task=gc",
            "--task=commit-graph",
        ],
    )?;
    Ok(())
}

/// Counts the loose objects and packs in `repo`'s object store with `git count-objects -v`.
pub fn count(repo: &Path) -> Result<Objects> {
    let text = cmd::run(repo, ["count-objects", "-v"])?;
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            .and_then(|value| value.trim().parse::<u64>().ok())
            .ok_or_else(|| {
                ignite_core::traits::Error::Io(format!(
                    "`git count-objects -v` printed no `{name}`: {text}"
                ))
            })
    };
    Ok(Objects {
        loose: field("count")?,
        packs: field("packs")?,
    })
}
