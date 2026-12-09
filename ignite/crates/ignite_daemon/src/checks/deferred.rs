//! Families a machine leaves to tip verification because its `families` list leaves them out,
//! as a cloud session's container leaves out the families `[pool.cloud] skips` names. The gate
//! never lists or builds such a family, so the landing would otherwise say nothing of it: it
//! names each one whose declared inputs the change touches as deferred to tip verification,
//! which the machines that run it do after the landing.
//!
//! A cloud session also refuses to check or land a change that touches a path
//! `[pool.cloud] refuse_paths` names ([`RefusedPathsVerb`]). Those are the paths whose changes
//! the skipped families exist to check, so deferring those families would let such a change
//! reach staging with none of them run. The ticket may have named no such file, so dispatch's
//! refusal alone does not cover it.

use std::path::Path;
use std::sync::Arc;

use ignite_core::config::{CLOUD_MACHINE_PREFIX, Config};
use ignite_core::ids::TreeId;
use ignite_core::inputs::{self, ChangedPaths};
use ignite_core::manifest::Kind;
use ignite_core::protocol::client::{Exit, Reply, Request};

use super::verbs::worktree_changes;
use super::{CheckSettings, Checks, OpenTree};
use crate::server::{Context, Verb};

impl Checks {
    /// The regression families this machine's `families` list leaves out whose declared inputs
    /// the tree's change touches, or may touch when that cannot be told. Empty on a machine
    /// that runs every family.
    pub(super) fn deferred_families(&self, ctx: &Context, tree: &OpenTree) -> Vec<String> {
        let Some(own) = &self.settings.families else {
            return Vec::new();
        };
        let changed = worktree_changes(self, ctx, tree).map(|c| ChangedPaths::new(&c.paths));
        self.settings
            .manifest
            .families
            .iter()
            .filter(|(name, declared)| {
                declared.family.kind == Kind::Regression && !own.contains(name)
            })
            .filter(|(name, declared)| {
                let Ok(changed) = &changed else {
                    return true;
                };
                let patterns = self.declared_patterns(ctx, tree, name, &declared.family);
                inputs::touches(&patterns, &tree.graph, changed).unwrap_or(true)
            })
            .map(|(name, _)| name.clone())
            .collect()
    }
}

impl Checks {
    /// The `ignite.toml` current on `repository.staging` (or `repository.green`), cached for this
    /// runner so a cloud command fetches it at most once.
    pub(super) fn cloud_config(&self, ctx: &Context) -> Option<&Config> {
        self.cloud_config
            .get_or_init(|| {
                crate::manifests::cloud_tip_config(ctx.git.as_ref(), &ctx.config.repository, true)
            })
            .as_ref()
    }

    /// Sets `settings.families` and `settings.tip_families` for `tree`.
    ///
    /// A cloud session uses `[pool.cloud]` from `repository.staging` (falling back to
    /// `repository.green` and then the daemon's own config) rather than the tree's
    /// `ignite.toml`, so a tree resumed from an older saved commit still respects skips added
    /// since, as the landing that rebases onto staging will. Fleet machines read `[machine.<hostname>]` from the tree's `ignite.toml`,
    /// keeping the daemon's own list when the file does not parse.
    pub(super) fn apply_machine_table(
        &self,
        ctx: &Context,
        path: &Path,
        tree: &TreeId,
        settings: &mut CheckSettings,
    ) {
        if settings.hostname.starts_with(CLOUD_MACHINE_PREFIX) {
            let machine = self
                .cloud_config(ctx)
                .and_then(|config| config.cloud_machine(&settings.hostname, &settings.manifest))
                .or_else(|| {
                    ctx.config
                        .cloud_machine(&settings.hostname, &settings.manifest)
                });
            if let Some(machine) = machine {
                settings.families = machine.families;
                settings.tip_families = machine.tip_families;
            }
            return;
        }
        // An `ignite.toml` the tree has but that does not parse leaves the runner's own list,
        // as it leaves the daemon's express commands (see `crate::land::express`).
        match crate::manifests::machine_table(path, &settings.hostname, &settings.manifest) {
            Ok(Some(machine)) => {
                settings.families = machine.as_ref().and_then(|m| m.families.clone());
                settings.tip_families = machine.and_then(|m| m.tip_families);
            }
            Ok(None) => {}
            Err(error) => eprintln!(
                "ignite: the ignite.toml of tree {tree} does not parse, so this machine runs \
                 the families its daemon read at start: {error}"
            ),
        }
    }

    /// The files the change in `tree` touches that a pattern of `[pool.cloud] refuse_paths`
    /// matches. Empty without a `[pool.cloud]`, and when git cannot compare the tree with
    /// staging: the gate then fails on its own, since it cannot scope the change either.
    pub fn refused_changes(&self, ctx: &Context, tree: &TreeId) -> Vec<String> {
        let cloud = self
            .cloud_config(ctx)
            .and_then(|config| config.pool.cloud.as_ref())
            .or(ctx.config.pool.cloud.as_ref());
        let Some(cloud) = cloud else {
            return Vec::new();
        };
        if cloud.refuse_paths.is_empty() {
            return Vec::new();
        }
        let Some(path) = self.trees.path(tree) else {
            return Vec::new();
        };
        let base = ignite_core::refname::tracking_ref(
            &ctx.config.repository.remote,
            &ctx.config.repository.staging,
        );
        let Ok(changes) = self.trees.changes(&path, &base) else {
            return Vec::new();
        };
        cloud
            .refused(&changes.paths)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
}

/// A cloud session's `check` or `land`, refused with exit 1 when the tree's change touches a
/// path `[pool.cloud] refuse_paths` names. The reply lists the files and tells the worker to
/// release the ticket for a macOS machine, whose landing gate runs the families the cloud skips.
pub struct RefusedPathsVerb {
    pub inner: Box<dyn Verb>,
    pub checks: Arc<Checks>,
}

impl RefusedPathsVerb {
    /// Wraps the session's `check` and `land` verbs, and returns any other verb as it is.
    pub fn wrap(verb: Box<dyn Verb>, checks: &Arc<Checks>) -> Box<dyn Verb> {
        if matches!(verb.name(), "check" | "land") {
            Box::new(RefusedPathsVerb {
                inner: verb,
                checks: checks.clone(),
            })
        } else {
            verb
        }
    }

    fn refusal(&self, ctx: &Context) -> Option<Reply> {
        let tree = ctx.tree.as_ref()?;
        let refused = self.checks.refused_changes(ctx, tree);
        if refused.is_empty() {
            return None;
        }
        Some(Reply::text(
            Exit::Usage,
            format!(
                "ignite {verb}: the cloud cannot {verb} this change, because it touches files \
                 matching [pool.cloud] refuse_paths, whose check families a container skips:\n  \
                 {files}\nCommit your work and run `ignite release --needs macos`, so that a Mac \
                 lands it with those families in its gate.",
                verb = self.inner.name(),
                files = refused.join("\n  "),
            ),
        ))
    }
}

impl Verb for RefusedPathsVerb {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        self.refusal(ctx)
            .unwrap_or_else(|| self.inner.run(ctx, req))
    }

    fn run_streaming(
        &self,
        ctx: &Context,
        req: &Request,
        progress: Option<&mut dyn FnMut(&str) -> bool>,
    ) -> Reply {
        self.refusal(ctx)
            .unwrap_or_else(|| self.inner.run_streaming(ctx, req, progress))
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
