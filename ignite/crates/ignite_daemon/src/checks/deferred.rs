//! Families a machine leaves to tip verification because its `families` list leaves them out,
//! as a cloud session's container leaves out the families `[pool.cloud] skips` names. The gate
//! never lists or builds such a family, so the landing would otherwise say nothing of it: it
//! names each one whose declared inputs the change touches as deferred to tip verification,
//! which the machines that run it do after the landing.

use ignite_core::inputs;
use ignite_core::manifest::Kind;

use super::verbs::worktree_changes;
use super::{Checks, OpenTree};
use crate::server::Context;

impl Checks {
    /// The regression families this machine's `families` list leaves out whose declared inputs
    /// the tree's change touches, or may touch when that cannot be told. Empty on a machine
    /// that runs every family.
    pub(super) fn deferred_families(&self, ctx: &Context, tree: &OpenTree) -> Vec<String> {
        let Some(own) = &self.settings.families else {
            return Vec::new();
        };
        let changes = worktree_changes(self, ctx, tree);
        self.settings
            .manifest
            .families
            .iter()
            .filter(|(name, declared)| {
                declared.family.kind == Kind::Regression && !own.contains(name)
            })
            .filter(|(name, declared)| {
                let Ok(changes) = &changes else {
                    return true;
                };
                let patterns = self.declared_patterns(ctx, tree, name, &declared.family);
                inputs::touched(&patterns, &tree.graph, &changes.paths)
                    .map_or(true, |touched| !touched.is_empty())
            })
            .map(|(name, _)| name.clone())
            .collect()
    }
}
