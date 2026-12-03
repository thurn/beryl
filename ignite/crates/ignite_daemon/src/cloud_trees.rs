//! The trees of a cloud session, whose container's checkout is its one tree (see
//! `crate::trees::checkout_only`), as claims and landing use them.
//!
//! The container may push no ref but a branch, and may delete none, because the provider's git
//! proxy refuses both. So a release sends the ticket's saved work to the hub as a git bundle,
//! which the hub's own machine pushes to the ticket's saved-work ref, and nothing here deletes
//! the saved-work ref after a landing or a close: the hub's machine does that. Freeing the
//! checkout leaves its files and processes alone, since the session itself works there.
//!
//! A lease for a compiling ticket first replaces the checkout's Cargo target directories with
//! the mirror's packed build of a green commit near the leased one (`crate::trees::seed_pack`).
//! It does so before the lease returns, not on a thread of its own as a tree seed does, because
//! the session's daemon ends with the command that started it: a thread still unpacking when
//! `ignite start` exited would be killed with it.

use std::path::Path;
use std::sync::Arc;

use ignite_core::ids::{Commit, SessionId, TicketId, TreeId};
use ignite_core::protocol::client::Request;
use ignite_core::traits::{Error, Result};

use crate::claim::{Lease, Saved, TreeDesk};
use crate::cloud_hub::{BundleFailure, CloudHub};
use crate::land::env::{GateTree, LandTrees, MachineTrees, TicketTree};
use crate::trees::{self, Trees};

/// [`TreeDesk`] of a cloud session: the machine's tree desk, saving through the hub.
pub struct CloudTreeDesk {
    pub inner: Arc<dyn TreeDesk>,
    pub trees: Trees,
    pub hub: Arc<CloudHub>,
    /// The integration branch, whose remote-tracking ref the bundle's commits start after.
    pub staging: String,
    /// The folder a bundle is written to while it is sent.
    pub scratch: std::path::PathBuf,
    /// The address of the mirror that holds packed builds (`[hub.mirror] url`); none unpacks
    /// nothing.
    pub packs: Option<String>,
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
        let lease = self
            .inner
            .lease(ticket, session, tip, compiles, files, start)?;
        if compiles
            && let (Lease::Leased(leased), Some(url)) = (&lease, &self.packs)
        {
            self.unpack(&leased.tree, url);
        }
        Ok(lease)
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
            Ok(Some((saved, commits))) => send(&self.hub, &file, saved, commits),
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
            "a cloud session saves its work only when it releases its ticket".to_owned(),
        ))
    }

    fn reset(&self, tree: &TreeId, _caller: Option<u32>) -> Result<()> {
        self.trees.free_checkout(tree)
    }

    fn drop_saved(&self, _ticket: &TicketId) -> Result<()> {
        Ok(())
    }

    fn set_ticket(&self, tree: &TreeId, ticket: &TicketId) -> Result<()> {
        self.inner.set_ticket(tree, ticket)
    }
}

impl CloudTreeDesk {
    /// Unpacks the mirror's build pack into `tree` and says what happened on the session's
    /// output. A failure leaves the tree to build from what it holds.
    fn unpack(&self, tree: &TreeId, url: &str) {
        let started = std::time::Instant::now();
        match self.trees.unpack_cloud_pack(tree, url) {
            Ok(trees::PackOutcome::Unpacked {
                commit,
                behind,
                bytes,
                dirs,
                touched,
            }) => eprintln!(
                "ignite: {tree} starts from the cloud build pack of {commit} ({behind} commits \
                 behind, {:.0} MB): replaced {}, and {touched} files differ from the pack's, in \
                 {:.1} s",
                bytes as f64 / 1e6,
                dirs.join(", "),
                started.elapsed().as_secs_f64(),
            ),
            Ok(trees::PackOutcome::Skipped(reason)) => {
                eprintln!("ignite: {tree} did not unpack a cloud build pack: {reason}");
            }
            Err(error) => eprintln!(
                "ignite: {tree} did not unpack a cloud build pack, so it builds from what it \
                 holds: {error}"
            ),
        }
    }
}

/// Sends the bundle in `file`, which holds `saved` in `commits` commits, and says what it saved.
/// A failure keeps the ticket held and the tree as it is (the release stops at the save), so
/// the work stays in the container, and its message says what to do next.
fn send(
    hub: &CloudHub,
    file: &Path,
    saved: ignite_git::save::Saved,
    commits: u32,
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
pub struct CloudLandTrees {
    pub inner: MachineTrees,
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

    /// There is no landing tree, so every pass gates in the ticket tree.
    fn lease_landing_keeping(
        &self,
        _holder: &str,
        _at: &Commit,
        _keep_free: usize,
    ) -> Result<Option<GateTree>> {
        Ok(None)
    }

    fn lease_landing_for_products(
        &self,
        _holder: &str,
        _at: &Commit,
        _products: &[String],
    ) -> Result<Option<GateTree>> {
        Ok(None)
    }

    fn release_landing(&self, tree: &TreeId, built_at: Option<&Commit>) -> Result<()> {
        self.inner.release_landing(tree, built_at)
    }

    fn release_ticket(&self, tree: &TreeId, _park_at: &Commit, _caller: Option<u32>) -> Result<()> {
        self.inner.trees.free_checkout(tree)
    }

    fn delete_saved(&self, _ticket: &TicketId) -> Result<()> {
        Ok(())
    }
}
