//! A step that runs in a tree before each build of a product that compiles, ahead of the wait
//! for the tree's seed. A cloud session uses it to replace the tree's Cargo target directories
//! with a nearer build pack from the hub's mirror (`crate::cloud_trees::Repack`).

use ignite_core::ids::TreeId;

use super::BuildManager;

/// The step, given the tree about to build. It returns once the tree may build.
pub type BeforeCompiling = Box<dyn Fn(&TreeId) + Send + Sync>;

impl BuildManager {
    /// Runs `step` before each build of a product that compiles ([`Product::uses_build_slot`]).
    /// Only the first step given is kept.
    ///
    /// [`Product::uses_build_slot`]: ignite_core::manifest::Product::uses_build_slot
    pub fn before_compiling(&self, step: BeforeCompiling) {
        let _ = self.before_compiling.set(step);
    }

    pub(super) fn run_before_compiling(&self, tree: &TreeId, product: &str) {
        let Some(step) = self.before_compiling.get() else {
            return;
        };
        let compiles = self.manifest(tree).is_ok_and(|manifest| {
            manifest
                .products
                .get(product)
                .is_some_and(ignite_core::manifest::Product::uses_build_slot)
        });
        if compiles {
            step(tree);
        }
    }
}
