//! The trees of a cloud session, whose container's checkout is its one tree (see
//! `crate::trees::checkout_only`), as claims and landing use them.
//!
//! The container may push no ref but a branch, and may delete none, because the provider's git
//! proxy refuses both. So a release sends the ticket's saved work to the hub as a git bundle,
//! which the hub's own machine pushes to the ticket's saved-work ref (as `crate::cloud_save`
//! does with the committed work after each check and each refused landing), and nothing here deletes
//! the saved-work ref after a landing or a close: the hub's machine does that. Freeing the
//! checkout leaves its files and processes alone, since the session itself works there.
//!
//! A lease for a compiling ticket first replaces the checkout's Cargo target directories with
//! the mirror's packed build of a green commit near the leased one (`crate::trees::seed_pack`).
//! It does so before the lease returns, not on a thread of its own as a tree seed does, because
//! the session's daemon ends with the command that started it: a thread still unpacking when
//! `ignite start` exited would be killed with it.
//!
//! After that, before each build that compiles, the tree takes a nearer pack if the mirror holds
//! one ([`Repack`]), so a gate after `ignite land` or `ignite sync` rebases the tree does not
//! compile every commit between the lease's pack and the new base.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use ignite_core::ids::{Commit, Handle, SessionId, TicketId, TreeId};
use ignite_core::protocol::client::Request;
use ignite_core::traits::{Error, Result};

use crate::claim::{Lease, Saved, TreeDesk};
use crate::cloud_hub::{BundleFailure, CloudHub};
use crate::land::env::{GateTree, LandTrees, MachineTrees, TicketTree};
use crate::trees::{self, TreeLease, Trees};

/// [`TreeDesk`] of a cloud session: the machine's tree desk, saving through the hub.
pub struct CloudTreeDesk {
    pub inner: Arc<dyn TreeDesk>,
    pub trees: Trees,
    pub hub: Arc<CloudHub>,
    /// The integration branch, whose remote-tracking ref the bundle's commits start after.
    pub staging: String,
    /// The folder a bundle is written to while it is sent.
    pub scratch: std::path::PathBuf,
}

impl TreeDesk for CloudTreeDesk {
    fn lease(
        &self,
        ticket: &TicketId,
        session: &SessionId,
        tip: &Commit,
        compiles: bool,
        files: &[String],
        start: &Request,
    ) -> Result<Lease> {
        self.inner
            .lease(ticket, session, tip, compiles, files, start)
    }

    /// Commits whatever the checkout holds as [`ignite_git::save`] does, and sends the commits
    /// the integration branch lacks to the hub as a bundle. The saved branch is the ref the hub
    /// pushed them to; it is empty when there was nothing to save.
    fn save(&self, tree: &TreeId, ticket: &TicketId) -> Result<Saved> {
        let config = self.trees.config();
        let path = self
            .trees
            .path(tree)
            .ok_or_else(|| Error::NotFound(format!("tree {tree}")))?;
        let message = format!("wip: {ticket} saved at release\n\n{}", trees::SAVED_TRAILER);
        let base = ignite_core::refname::tracking_ref(&config.remote, &self.staging);
        std::fs::create_dir_all(&self.scratch)?;
        let file = self
            .scratch
            .join(format!("ignite-{ticket}-{}.bundle", std::process::id()));
        let bundled =
            ignite_git::save::bundle(&path, &config.save_branch(ticket), &message, &base, &file);
        let sent = match bundled {
            Ok(Some((saved, commits))) => {
                // As at a fleet release, a failed diff leaves the saved files empty rather than
                // failing a release whose work is about to be sent.
                let files = ignite_git::changed::since_fork(&path, &base, &saved.commit)
                    .unwrap_or_default();
                send(&self.hub, &file, saved, commits, files)
            }
            Ok(None) => Ok(Saved::default()),
            Err(error) => Err(error),
        };
        let _ = std::fs::remove_file(&file);
        sent
    }

    fn save_for_recovery(
        &self,
        _tree: &TreeId,
        _ticket: &TicketId,
        _session: &SessionId,
        _still_orphaned: &dyn Fn() -> Result<bool>,
    ) -> Result<Option<Saved>> {
        Err(Error::Invalid(
            "a cloud session saves its work when it releases its ticket, and its committed work \
             after each check and each refused landing"
                .to_owned(),
        ))
    }

    fn reset(&self, tree: &TreeId, _caller: Option<u32>) -> Result<()> {
        self.trees.free_checkout(tree)
    }

    fn drop_saved(&self, _ticket: &TicketId) -> Result<()> {
        Ok(())
    }

    fn unlanded(&self, tree: &TreeId) -> Result<Vec<String>> {
        let path = self
            .trees
            .path(tree)
            .ok_or_else(|| Error::NotFound(format!("tree {tree}")))?;
        let base = ignite_core::refname::tracking_ref(&self.trees.config().remote, &self.staging);
        ignite_git::refs::unlanded(&path, &base)
    }

    fn set_ticket(&self, tree: &TreeId, ticket: &TicketId) -> Result<()> {
        self.inner.set_ticket(tree, ticket)
    }
}

/// Says on the session's output what an unpack of a cloud build pack into `tree` did. `took`
/// says what the tree did with a pack it unpacked.
pub(crate) fn report(
    tree: &TreeId,
    result: &std::result::Result<trees::PackOutcome, String>,
    started: std::time::Instant,
    took: &str,
) {
    match result {
        Ok(trees::PackOutcome::Unpacked {
            commit,
            behind,
            bytes,
            dirs,
            touched,
            outside,
            shortfall,
        }) => {
            eprintln!(
                "ignite: {tree} {took} the cloud build pack of {commit} ({behind} commits \
                 behind, {:.0} MB): replaced {}, and {touched} files differ from the pack's, in \
                 {:.1} s",
                *bytes as f64 / 1e6,
                dirs.iter()
                    .cloned()
                    .chain(outside.iter().map(|p| p.display().to_string()))
                    .collect::<Vec<_>>()
                    .join(", "),
                started.elapsed().as_secs_f64(),
            );
            if let Some(shortfall) = shortfall {
                eprintln!(
                    "ignite: pack {}: {shortfall}",
                    commit.as_str().get(..7).unwrap_or(commit.as_str())
                );
            }
        }
        Ok(trees::PackOutcome::Skipped(reason)) => {
            eprintln!("ignite: {tree} did not unpack a cloud build pack: {reason}");
        }
        Err(error) => eprintln!(
            "ignite: {tree} did not unpack a cloud build pack, so it builds from what it holds: \
             {error}"
        ),
    }
}

/// Takes a nearer build pack into a cloud tree before a build that compiles
/// ([`Trees::refresh_cloud_pack`]), once for each commit the tree has checked out: the first
/// build of a command, and the first after `ignite land` or `ignite sync` rebases the tree.
/// The pack replacement waits for commands using the tree's build directories.
pub struct Repack {
    trees: crate::trees::TreeBuildControl,
    /// The mirror's address (`[hub.mirror] url`).
    url: String,
    /// `[pool.cloud] repack_paths`.
    paths: Vec<String>,
    /// The commit each tree had checked out when it last looked.
    looked: Mutex<HashMap<TreeId, Commit>>,
}

impl Repack {
    /// Runs before each build of `builds` that compiles, in the trees of `trees`.
    pub fn attach(
        builds: &crate::build::BuildManager,
        trees: &Trees,
        url: String,
        paths: Vec<String>,
    ) {
        let repack = Repack {
            trees: trees.build_control(),
            url,
            paths,
            looked: Mutex::new(HashMap::new()),
        };
        builds.before_compiling(Box::new(move |tree| repack.before_build(tree)));
    }

    /// Unpacks deferred `outside` folders from the mirror at `url` right before a check family
    /// that needs them executes uncached checks.
    pub fn attach_outside(
        checks: &crate::checks::Checks,
        trees: &Trees,
        config: &ignite_core::config::Config,
    ) {
        let url = config.hub.mirror.as_ref().map(|mirror| mirror.url.clone());
        let control = trees.build_control();
        checks.before_family(Box::new(move |tree, family| {
            let Some(trees) = control.trees() else {
                return Ok(None);
            };
            let guard = trees.hold_outside_cache(tree, family)?;
            let Some(url) = url
                .as_deref()
                .filter(|_| trees.has_deferred_outside(tree, family))
            else {
                return Ok(guard);
            };
            let started = std::time::Instant::now();
            report(
                tree,
                &trees.unpack_cloud_outside(tree, url, family, &trees::fetch_from_mirror),
                started,
                &format!("unpacked {family} from"),
            );
            Ok(guard)
        }));
    }

    fn before_build(&self, tree: &TreeId) {
        let Some(trees) = self.trees.trees() else {
            return;
        };
        let Some(head) = trees
            .path(tree)
            .and_then(|path| ignite_git::refs::head(&path).ok())
        else {
            return;
        };
        let mut looked = self.looked.lock().unwrap_or_else(PoisonError::into_inner);
        if looked.get(tree) == Some(&head) {
            return;
        }
        let started = std::time::Instant::now();
        let result =
            trees.refresh_cloud_pack(tree, &self.url, &self.paths, &trees::fetch_from_mirror);
        // A pack the mirror holds but this tree cannot take says nothing new on every build.
        if !matches!(result, Ok(trees::PackOutcome::Skipped(_))) {
            report(tree, &result, started, "now builds from");
        }
        if crate::steps::current().is_none_or(|activity| !activity.cancelled()) {
            looked.insert(tree.clone(), head);
        }
    }
}

/// Sends the bundle in `file`, which holds `saved` in `commits` commits changing `files`, and
/// says what it saved.
/// A failure keeps the ticket held and the tree as it is (the release stops at the save), so
/// the work stays in the container, and its message says what to do next.
fn send(
    hub: &CloudHub,
    file: &Path,
    saved: ignite_git::save::Saved,
    commits: u32,
    files: Vec<String>,
) -> Result<Saved> {
    let bytes = std::fs::read(file).map_err(|e| Error::Io(format!("{}: {e}", file.display())))?;
    let ticket = hub.ticket_id();
    let kept = format!(
        "{ticket} is still held, and its work is still in this tree (commit {})",
        saved.commit
    );
    match hub.send_bundle(&bytes) {
        Ok(stored) => Ok(Saved {
            branch: stored.saved,
            commits,
            uncommitted: saved.uncommitted,
            files,
        }),
        Err(BundleFailure::NotSaved(reason)) => Err(Error::Invalid(format!(
            "the hub did not save the work of {ticket}: {reason}. {kept}."
        ))),
        // Never read as a failed push: the hub may have pushed before the answer was lost.
        Err(BundleFailure::Unconfirmed(reason)) => Err(Error::Unreachable(format!(
            "the hub did not confirm that it saved the work of {ticket}, and may have pushed it \
             to {branch} anyway: {reason}. {kept}. Before you run the release again, check \
             whether {branch} on the remote holds commit {commit} (`git ls-remote <remote> \
             {branch}`).",
            branch = saved.branch,
            commit = saved.commit,
        ))),
    }
}

/// [`LandTrees`] of a cloud session: a landing gates in the checkout, which is the ticket tree,
/// and leaves the saved-work ref for the hub to delete.
///
/// A container has no landing tree, but a landing still needs one for a moment: to run the
/// `[land] recheck_on_overlap` checks on a replay onto a tip that moved, and to rerun a failing
/// check at the tip to see whether staging already fails it. On 2026-12-03 a cloud worker's
/// finished, checked ticket was refused four times with "no landing tree is free" for that
/// reason, and on a busy staging every cloud landing would be. So the checkout itself is lent:
/// a clean checkout is detached at the commit asked for, and given back on its branch's
/// current tip when the landing releases it. Those uses run one at a time, after the gate.
pub struct CloudLandTrees {
    pub inner: MachineTrees,
    /// The checkout while it is lent as a landing tree.
    pub lent: std::sync::Mutex<Option<Lent>>,
}

/// The checkout lent as a landing tree, and the branch to put it back on.
#[derive(Clone, Debug)]
pub struct Lent {
    pub tree: TreeId,
    pub path: std::path::PathBuf,
    pub branch: String,
    owner: Option<Handle>,
}

impl CloudLandTrees {
    #[must_use]
    pub fn new(inner: MachineTrees) -> Self {
        Self {
            inner,
            lent: std::sync::Mutex::new(None),
        }
    }

    fn lent(&self) -> std::sync::MutexGuard<'_, Option<Lent>> {
        self.lent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Detaches the clean, leased checkout at `at` and returns it as a landing tree; `None` when
    /// the checkout has edits, no lease or no branch, since lending it would lose them, and when
    /// it already holds `at` on its branch. A landing's gate asks for a landing tree at the
    /// rebased commit, which the checkout holds, so the gate keeps running in the ticket tree
    /// and only the rechecks at other commits borrow it.
    fn lend(&self, at: &Commit, owner: Option<&Handle>) -> Result<Option<TreeLease>> {
        let mut lent = self.lent();
        if let Some(held) = lent.as_ref() {
            if held.owner.as_ref() != owner {
                return Ok(None);
            }
            if self.inner.head(&held.path)? != *at {
                ignite_git::worktree::checkout_detached(&held.path, at)?;
            }
            return Ok(Some(held.lease(at)));
        }
        let status = self.inner.trees.status()?;
        let Some(row) = status
            .trees
            .into_iter()
            .find(|row| row.kind == trees::Kind::Ticket && row.state == "leased")
        else {
            return Ok(None);
        };
        let Some(branch) = self.inner.branch(&row.path)? else {
            return Ok(None);
        };
        if self.inner.head(&row.path)? == *at || !self.inner.uncommitted(&row.path)?.is_empty() {
            return Ok(None);
        }
        ignite_git::worktree::checkout_detached(&row.path, at)?;
        let held = Lent {
            tree: row.tree,
            path: row.path,
            branch,
            owner: owner.cloned(),
        };
        let lease = held.lease(at);
        *lent = Some(held);
        Ok(Some(lease))
    }

    /// Puts the checkout back on its branch at the branch's current tip.
    fn restore(&self, owner: Option<&Handle>, tree: Option<&TreeId>) -> Result<()> {
        let mut lent = self.lent();
        let Some(held) = lent.as_ref().filter(|held| {
            held.owner.as_ref() == owner && tree.is_none_or(|tree| tree == &held.tree)
        }) else {
            return Ok(());
        };
        let name = format!("refs/heads/{}", held.branch);
        let tip = ignite_git::refs::local_ref(&held.path, &name)?
            .ok_or_else(|| Error::NotFound(format!("branch {} of {}", held.branch, held.tree)))?;
        ignite_git::worktree::check_out_keeping(&held.path, &held.branch, &tip)?;
        *lent = None;
        Ok(())
    }
}

impl Lent {
    fn lease(&self, at: &Commit) -> TreeLease {
        TreeLease {
            tree: self.tree.clone(),
            path: self.path.clone(),
            branch: self.branch.clone(),
            at: at.clone(),
        }
    }
}

impl crate::host::LandingTrees for CloudLandTrees {
    fn lease(
        &self,
        _holder: &str,
        owner: &Handle,
        at: &Commit,
        _keep_free: usize,
    ) -> Result<Option<TreeLease>> {
        self.lend(at, Some(owner))
    }

    fn release(&self, owner: &Handle, tree: &TreeId, _built: Option<&Commit>) -> Result<()> {
        self.restore(Some(owner), Some(tree))
    }

    fn abandon(&self, owner: &Handle) -> Result<()> {
        self.restore(Some(owner), None)
    }
}

impl LandTrees for CloudLandTrees {
    fn ticket_tree(&self, tree: &TreeId) -> Result<Option<TicketTree>> {
        self.inner.ticket_tree(tree)
    }

    fn branch(&self, path: &Path) -> Result<Option<String>> {
        self.inner.branch(path)
    }

    fn head(&self, path: &Path) -> Result<Commit> {
        self.inner.head(path)
    }

    fn uncommitted(&self, path: &Path) -> Result<Vec<String>> {
        self.inner.uncommitted(path)
    }

    fn commits(&self, path: &Path, from: &Commit, to: &Commit) -> Result<Vec<Commit>> {
        self.inner.commits(path, from, to)
    }

    fn subjects(&self, path: &Path, from: &Commit, to: &Commit) -> Result<Vec<String>> {
        self.inner.subjects(path, from, to)
    }

    fn is_ancestor(&self, path: &Path, ancestor: &Commit, descendant: &Commit) -> Result<bool> {
        self.inner.is_ancestor(path, ancestor, descendant)
    }

    fn seed_for_gate(&self, tree: &TreeId, built: &Commit, at: &Commit) -> Option<String> {
        self.inner.seed_for_gate(tree, built, at)
    }

    /// There is no landing tree, so every pass gates in the ticket tree, and a landing that
    /// needs a second tree for a moment borrows the checkout (see [`CloudLandTrees`]).
    fn lease_landing_keeping(
        &self,
        _holder: &str,
        at: &Commit,
        _keep_free: usize,
    ) -> Result<Option<GateTree>> {
        self.lend(at, None).map(|lease| {
            lease.map(|lease| GateTree {
                tree: lease.tree,
                path: lease.path,
            })
        })
    }

    fn lease_landing_for_products(
        &self,
        holder: &str,
        at: &Commit,
        _products: &[String],
    ) -> Result<Option<GateTree>> {
        self.lease_landing_keeping(holder, at, 0)
    }

    fn release_landing(&self, tree: &TreeId, _built_at: Option<&Commit>) -> Result<()> {
        self.restore(None, Some(tree))
    }

    fn release_ticket(&self, tree: &TreeId, _park_at: &Commit, _caller: Option<u32>) -> Result<()> {
        self.inner.trees.free_checkout(tree)
    }

    fn delete_saved(&self, _ticket: &TicketId) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "cloud_trees_tests.rs"]
mod tests;
