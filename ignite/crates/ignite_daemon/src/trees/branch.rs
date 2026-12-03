//! A ticket's branch can be checked out in only one worktree at a time, so a lease first frees
//! it from any other tree that still has it.
//!
//! A tree normally lets go of its ticket's branch when it is reset to its park branch at a
//! release. When that reset fails (a verb that would not stop, or a lock left by a command the
//! release killed), the release still goes through at the hub, and the tree keeps the branch
//! until a later retry resets it. Meanwhile the hub gives the ticket to the next worker, whose
//! `ignite start` failed because git refused to check the branch out a second time: a worker
//! had to detach the old tree by hand before it could start the ticket. The hub lets one
//! session hold a ticket, so another of these trees on the branch is always such a leftover.

use std::path::Path;

use ignite_core::ids::Commit;
use ignite_core::traits::{Error, Result};
use ignite_git::worktree;
use ignite_store::local::trees as store;

use super::Trees;

impl Trees {
    /// Puts the tree at `path` on `branch` at `at`, as a clean checkout that keeps its build
    /// directories, after freeing the branch from any other tree.
    pub(super) fn check_out_branch(&self, path: &Path, branch: &str, at: &Commit) -> Result<()> {
        // The main checkout as the one tree: refuse rather than overwrite local changes (see
        // `checkout_only.rs`).
        if self.inner.config.checkout_only {
            return worktree::check_out_keeping(path, branch, at);
        }
        self.free_branch(path, branch)?;
        worktree::reset(path, branch, at, &self.inner.config.keep.get())
    }

    /// Detaches recorded trees that have `branch` checked out. Unmanaged worktrees, including
    /// the main checkout, are left alone, and the lease is refused if one holds the branch.
    ///
    /// The refusal is Ignite's own. Before 2.44, git's `checkout --force -B` re-pointed a
    /// branch that another worktree had checked out instead of refusing, so on a machine with
    /// an older git (Ubuntu 24.04 ships 2.43) a lease moved the branch under an unmanaged
    /// worktree's local work.
    fn free_branch(&self, path: &Path, branch: &str) -> Result<()> {
        let config = &self.inner.config;
        let recorded = store::all(&self.lock().db).map_err(|e| super::store_error(&e))?;
        for other in worktree::list(&config.repo)? {
            if other.branch.as_deref() != Some(branch) || other.path == path {
                continue;
            }
            let managed = recorded.iter().any(|row| {
                let recorded = Path::new(&row.path);
                recorded == other.path
                    || ignite_os::paths::canonicalize(recorded).is_ok_and(|p| p == other.path)
            });
            if !managed {
                return Err(Error::Conflict(format!(
                    "{branch} is checked out in {}, which Ignite does not manage",
                    other.path.display()
                )));
            }
            if let Some(head) = &other.head {
                worktree::detach(&other.path, head)?;
                eprintln!(
                    "ignite: detached {} from {branch}, which a release left checked out there",
                    other.path.display()
                );
            }
        }
        Ok(())
    }
}
