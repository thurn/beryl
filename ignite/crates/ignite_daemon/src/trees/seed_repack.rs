//! Taking a nearer build pack into a cloud tree after its lease.
//!
//! A lease unpacks the mirror's pack nearest the leased commit (`seed_pack.rs`). The worker then
//! writes for 10 to 30 minutes, and `ignite land` rebases the tree onto a tip that has moved on.
//! The gate's build then compiles every commit between the unpacked pack and the new base: when
//! one of them changes a crate that most others depend on, that build took more than 1,400 s on
//! a container's 4 cores, even when the mirror held a pack of a much nearer commit by then.
//!
//! So before a build that compiles, a cloud tree looks for a better pack
//! ([`Trees::refresh_cloud_pack`], called through `crate::cloud_trees::Repack`). A pack is
//! better when the mirror holds it, it is the checked-out commit or one of its first-parent
//! ancestors, it is newer than the pack last unpacked into the tree (which [`recorded`] names),
//! and a file that the configured patterns name changed between the two. It is unpacked as at
//! the lease, which touches every file that differs from the pack's commit, so the worker's own
//! changes are rebuilt.

use std::fs;
use std::path::Path;

use ignite_core::ids::{Commit, TreeId};
use ignite_core::inputs::path_matches;
use ignite_git::{changed, refs};

use super::super::slots::invalidate_artifacts;
use super::super::{Seeding, Trees};
use super::lookup::{find, recent};
use super::{
    Fetch, Found, Outcome, Pack, cargo_home, clear, home, lock_for_pack, recorded, rustc_version,
    staging, unpack_in,
};

/// What a look for a better pack decided.
#[derive(Debug)]
pub(super) enum Choice {
    /// Unpack this pack.
    Take(Found),
    /// Keep the tree's build, for the reason given.
    Keep(String),
}

/// Whether the mirror at `url`, read through `fetch`, holds a better pack for `checkout` than
/// the pack of `recorded`. `paths` are the patterns of which a changed file makes a newer pack
/// better; none makes any change count.
pub(super) fn choose(
    url: &str,
    checkout: &Path,
    recorded: Option<&Commit>,
    paths: &[String],
    fetch: &Fetch<'_>,
) -> Result<Choice, String> {
    let Some(recorded) = recorded else {
        return Ok(Choice::Keep(
            "no build pack was unpacked into the checkout".to_owned(),
        ));
    };
    let head = refs::head(checkout).map_err(|e| e.to_string())?;
    if head == *recorded {
        return Ok(Choice::Keep(format!(
            "the checkout is at {head}, the commit of its pack"
        )));
    }
    let found = find(url, checkout, &head, Some(recorded), fetch)?
        .or_else(|| recent(url, checkout, &head, Some(recorded), fetch).next());
    let Some(found) = found else {
        return Ok(Choice::Keep(format!(
            "the mirror has no pack newer than {recorded} among {head} and its nearby or \
             recently indexed first-parent ancestors"
        )));
    };
    if !refs::is_ancestor(checkout, recorded, &found.commit).unwrap_or(false) {
        return Ok(Choice::Keep(format!(
            "the pack of {} is not newer than the pack of {recorded}",
            found.commit
        )));
    }
    let differing =
        changed::between(checkout, recorded, &found.commit).map_err(|e| e.to_string())?;
    let counts = |path: &String| paths.is_empty() || paths.iter().any(|p| path_matches(p, path));
    if !differing.iter().any(counts) {
        return Ok(Choice::Keep(format!(
            "no file that would make a build slow changed between the pack of {recorded} and the \
             newer pack of {}",
            found.commit
        )));
    }
    Ok(Choice::Take(found))
}

impl Trees {
    /// Replaces `tree`'s Cargo target directories with a better pack from the mirror at `url`
    /// ([`choose`]). Waits for commands using the existing directories before unpacking,
    /// excludes new readers until the replacement is recorded, and records the pack as
    /// [`Trees::unpack_cloud_pack`] does.
    pub fn refresh_cloud_pack(
        &self,
        tree: &TreeId,
        url: &str,
        paths: &[String],
        fetch: &Fetch<'_>,
    ) -> Result<Outcome, String> {
        self.refresh_cloud_pack_with(tree, url, paths, fetch, &super::free_bytes)
    }

    /// [`Trees::refresh_cloud_pack`], measuring free space with `free` ([`Pack::free`]), so a
    /// test does not depend on the free space of the real volume that holds its checkout.
    fn refresh_cloud_pack_with(
        &self,
        tree: &TreeId,
        url: &str,
        paths: &[String],
        fetch: &Fetch<'_>,
        free: &dyn Fn(&Path) -> Option<u64>,
    ) -> Result<Outcome, String> {
        let checkout = self
            .path(tree)
            .ok_or_else(|| format!("tree {tree} has no path"))?;
        let url = url.trim_end_matches('/');
        let prior = recorded(&checkout);
        let mut choice = choose(url, &checkout, prior.as_ref(), paths, fetch)?;
        let mut command = match choice {
            Choice::Keep(reason) => return Ok(Outcome::Skipped(reason)),
            Choice::Take(_) => lock_for_pack(&checkout, tree)?,
        };
        // Another daemon can take a pack while we wait for the checkout's command lock.
        let current = recorded(&checkout);
        if current != prior {
            choice = choose(url, &checkout, current.as_ref(), paths, fetch)?;
        }
        let found = match choice {
            Choice::Keep(reason) => return Ok(Outcome::Skipped(reason)),
            Choice::Take(found) => found,
        };
        let _seeding = Seeding::start(checkout.clone(), tree.clone());
        let _step = crate::steps::during("unpacking a nearer cloud build pack");
        let rustc = rustc_version(&checkout)?;
        let staging = staging(&checkout);
        clear(&staging)?;
        let result = unpack_in(
            &Pack {
                url,
                checkout: &checkout,
                dirs: &self.inner.config.keep.get(),
                rustc: &rustc,
                cargo_home: &cargo_home()?,
                home: &home()?,
                built: None,
                required: paths,
                free,
                fallback: None,
            },
            &found,
            &staging,
            || {
                invalidate_artifacts(&mut command).map_err(|error| error.to_string())?;
                self.inner.builds.forget(tree);
                Ok(())
            },
        );
        let _ = fs::remove_dir_all(&staging);
        let outcome = result?;
        self.took(tree, &checkout, &outcome)?;
        Ok(outcome)
    }
}

#[cfg(test)]
#[path = "seed_repack_tests.rs"]
mod tests;
