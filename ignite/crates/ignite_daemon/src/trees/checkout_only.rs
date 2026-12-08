//! A machine whose main checkout is its one tree, as a cloud session's container is: the
//! checkout is the only ticket tree, and a landing gates in it because there is no landing tree
//! (see `crate::land::passes`). No worktree is added and nothing is prebuilt. No other tree's
//! build is copied in, since there is no other tree, but a cloud session's lease for a compiling
//! ticket replaces the checkout's Cargo target directories with a packed build of a green commit
//! from the hub's mirror (`seed_pack.rs`, started by `crate::cloud_trees`). After that the
//! checkout's own build directories are the build every check reuses.
//!
//! The checkout is the container's working copy, where the session's own files may sit, so a
//! lease checks the ticket's branch out without `--force` and without cleaning, and freeing the
//! tree leaves the checkout as it is rather than resetting it.

use std::path::Path;

use ignite_core::config::Config;
use ignite_core::ids::TreeId;
use ignite_core::manifest::Manifest;
use ignite_core::traits::{Error, Result};
use ignite_store::local::trees as store;

use super::{Kind, TreeConfig, Trees, store_error};

/// The tree ID of the main checkout when it is the machine's one tree.
pub const CHECKOUT_TREE: &str = "checkout";

impl TreeConfig {
    /// The trees of a machine whose main checkout `repo` is its one tree. The trees folder is
    /// the checkout's parent, which is the folder that holds the checkout's row.
    pub fn checkout_only(repo: &Path, config: &Config, manifest: &Manifest) -> TreeConfig {
        let (keep, _, _) = Self::products(manifest);
        TreeConfig {
            repo: repo.to_path_buf(),
            dir: repo.parent().unwrap_or(repo).to_path_buf(),
            remote: config.repository.remote.clone(),
            saved: config.repository.saved_prefix().to_owned(),
            branches: Vec::new(),
            ticket_tree_ceiling: 0,
            landing_trees: 0,
            keep: keep.into(),
            prebuild: Vec::new().into(),
            prebuild_outputs: std::collections::BTreeMap::new().into(),
            compiled_outputs: Self::compiled_outputs(manifest).into(),
            outside_reclaim: config
                .pool
                .cloud
                .as_ref()
                .and_then(|cloud| super::OutsideReclaim::new(&cloud.outside_reclaim))
                .into(),
            checkout_only: true,
        }
    }
}

impl Trees {
    /// Records the main checkout as the free ticket tree [`CHECKOUT_TREE`] if it has no row
    /// yet. A row from an earlier command in the same container is kept with its lease.
    pub fn adopt_checkout(&self) -> Result<()> {
        let config = &self.inner.config;
        if !config.checkout_only {
            return Err(Error::Invalid(
                "only a machine whose checkout is its one tree adopts it".to_owned(),
            ));
        }
        let locked = self.lock();
        if store::get(&locked.db, CHECKOUT_TREE)
            .map_err(|e| store_error(&e))?
            .is_some()
        {
            return Ok(());
        }
        let id = TreeId::new(CHECKOUT_TREE).expect("a tree ID is a token");
        let path = ignite_os::paths::canonicalize(&config.repo).unwrap_or(config.repo.clone());
        let mut row = super::setup::resetting_tree(&path, &id, Kind::Ticket);
        store::State::Free.as_str().clone_into(&mut row.state);
        store::upsert(&locked.db, &row).map_err(|e| store_error(&e))?;
        self.record_tree_event(&locked, &id, "tree-create", None, None, None);
        Ok(())
    }

    /// Frees the checkout's lease without touching its files or its processes.
    pub fn free_checkout(&self, tree: &TreeId) -> Result<()> {
        let locked = self.lock();
        store::release(&locked.db, tree.as_str(), None, &self.now())
            .map(|_| ())
            .map_err(|e| store_error(&e))
    }
}
