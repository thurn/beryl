//! Saving a cloud session's committed work as it goes, not only when it releases its ticket.
//!
//! A container's work reaches the remote only through the hub (see `crate::cloud_trees`), and a
//! container that stalls, crashes or is frozen never releases: the launcher gives its ticket
//! back when it goes silent, and the container's commits died with it. On 2026-12-03 a session
//! that had made three commits and passed most of `ignite check` lost all of them that way. So
//! after each `ignite check`, whatever its result, and after each `ignite land` that did not
//! land, the session's daemon sends the ticket's committed work to the hub as a bundle, which
//! the hub's machine pushes to the ticket's saved-work ref as it does a release's. A later
//! release or landing replaces it as before, and the launcher's give-back names the ref.
//!
//! Only committed work is sent: edits that are not committed stay in the container until a
//! release saves them. A bundle is sent only for a `HEAD` that differs from the last one the hub
//! confirmed, which is kept in a file beside the bundles because each `ignite` command runs a
//! daemon of its own; every bundle counts against the session's quota of saved work.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignite_core::ids::TreeId;
use ignite_core::protocol::client::{Exit, Reply, Request};

use crate::cloud_hub::{BundleFailure, CloudHub};
use crate::server::{Context, Verb};
use crate::trees::Trees;

/// Sends a cloud session's committed work to the hub.
pub struct CloudSaver {
    pub trees: Trees,
    pub hub: Arc<CloudHub>,
    /// The integration branch, whose remote-tracking ref the bundle's commits start after.
    pub staging: String,
    /// The folder a bundle is written to while it is sent, which also keeps the last commit the
    /// hub confirmed.
    pub scratch: PathBuf,
}

impl CloudSaver {
    /// Sends the committed work of `tree` unless the hub already has its `HEAD`, and returns a
    /// line saying what happened, or `None` when nothing was sent. A failure never fails the
    /// verb that asked: the work is still in the container.
    pub fn save_committed(&self, tree: &TreeId) -> Option<String> {
        let path = self.trees.path(tree)?;
        let ticket = self.hub.ticket_id();
        let config = self.trees.config();
        let base = ignite_core::refname::tracking_ref(&config.remote, &self.staging);
        let head = match ignite_git::refs::local_ref(&path, "HEAD") {
            Ok(Some(head)) => head,
            Ok(None) => return None,
            Err(error) => return Some(format!("its HEAD could not be read: {error}")),
        };
        let sent = self.sent_file();
        if std::fs::read_to_string(&sent).is_ok_and(|last| last.trim() == head.as_str()) {
            return None;
        }
        if let Err(error) = std::fs::create_dir_all(&self.scratch) {
            return Some(format!("{}: {error}", self.scratch.display()));
        }
        let file = self.scratch.join(format!(
            "ignite-{ticket}-{}-committed.bundle",
            std::process::id()
        ));
        let line = self.send(&path, &config.save_branch(ticket), &base, &file);
        let _ = std::fs::remove_file(&file);
        line
    }

    fn send(&self, path: &Path, branch: &str, base: &str, file: &Path) -> Option<String> {
        let (saved, commits) = match ignite_git::save::bundle_committed(path, branch, base, file) {
            Ok(Some(bundled)) => bundled,
            Ok(None) => return None,
            Err(error) => return Some(format!("its committed work was not bundled: {error}")),
        };
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) => return Some(format!("{}: {error}", file.display())),
        };
        match self.hub.send_bundle(&bytes) {
            Ok(stored) => {
                let _ = std::fs::write(self.sent_file(), saved.commit.as_str());
                Some(format!(
                    "sent its committed work ({commits} commits up to {}) to {}",
                    saved.commit, stored.saved
                ))
            }
            Err(BundleFailure::NotSaved(reason) | BundleFailure::Unconfirmed(reason)) => {
                Some(format!("its committed work was not saved: {reason}"))
            }
        }
    }

    /// The file that holds the last `HEAD` the hub confirmed for this session's ticket.
    fn sent_file(&self) -> PathBuf {
        self.scratch
            .join(format!("ignite-{}-sent", self.hub.ticket_id()))
    }
}

/// A verb of a cloud session that saves the session's committed work when it ends: `check`
/// after any result, `land` only when it did not land, since a landing leaves nothing to save.
pub struct SavingVerb {
    pub inner: Box<dyn Verb>,
    pub saver: Arc<CloudSaver>,
}

impl SavingVerb {
    /// Wraps the session's `check` and `land` verbs, and returns any other verb as it is.
    pub fn wrap(verb: Box<dyn Verb>, saver: &Arc<CloudSaver>) -> Box<dyn Verb> {
        if matches!(verb.name(), "check" | "land") {
            Box::new(SavingVerb {
                inner: verb,
                saver: saver.clone(),
            })
        } else {
            verb
        }
    }

    fn after(&self, ctx: &Context, reply: &Reply) {
        let landed = self.inner.name() == "land" && reply.exit == Exit::Success;
        if landed || reply.exit == Exit::Running {
            return;
        }
        let Some(tree) = ctx.tree.as_ref() else {
            return;
        };
        if let Some(line) = self.saver.save_committed(tree) {
            eprintln!("ignite: {} {line}", self.saver.hub.ticket_id());
        }
    }
}

impl Verb for SavingVerb {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let reply = self.inner.run(ctx, req);
        self.after(ctx, &reply);
        reply
    }

    fn run_streaming(
        &self,
        ctx: &Context,
        req: &Request,
        progress: Option<&mut dyn FnMut(&str) -> bool>,
    ) -> Reply {
        let reply = self.inner.run_streaming(ctx, req, progress);
        self.after(ctx, &reply);
        reply
    }

    fn keeps_its_own_wait(&self) -> bool {
        self.inner.keeps_its_own_wait()
    }

    fn needs_the_tree_lease(&self) -> bool {
        self.inner.needs_the_tree_lease()
    }

    fn blocks_update(&self) -> bool {
        self.inner.blocks_update()
    }

    fn holds_the_tree(&self) -> bool {
        self.inner.holds_the_tree()
    }

    fn waits_for_a_held_tree(&self) -> bool {
        self.inner.waits_for_a_held_tree()
    }
}
