//! Landing trees: they stay at the tip, and a landing or a tip verification leases one so that
//! it builds only what one change added.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use ignite_core::ids::{Commit, Handle, TicketId, TreeId};
use ignite_core::traits::{Error, Result};
use ignite_git::{changed, worktree};
use ignite_store::local::builds;
use ignite_store::local::trees as store;

use super::{Kind, Locked, TreeLease, Trees, choice, head, owner_alive, park_branch, store_error};

impl Trees {
    /// Leases a free landing tree at `tip` to a holder without a handle, such as tip
    /// verification, the one built nearest the tip; `None` when all are busy.
    pub fn lease_landing(&self, holder: &str, tip: &Commit) -> Result<Option<TreeLease>> {
        self.lease_landing_keeping(holder, None, tip, 0)
    }

    /// Leases a landing tree at `tip` to the verb with the handle `owner`, such as a landing,
    /// and records the handle with the lease. A verb run again after a restart gets back the
    /// tree its handle held, untouched when it is already at `tip` (the commands still running
    /// in it are taken over, see `crate::adopt`) and reset to `tip` otherwise. Any other verb
    /// gets the free tree built nearest the tip; `None` when all are busy.
    pub fn lease_landing_for(
        &self,
        holder: &str,
        owner: &Handle,
        tip: &Commit,
    ) -> Result<Option<TreeLease>> {
        self.lease_landing_keeping(holder, Some(owner), tip, 0)
    }

    /// Leases a free landing tree at `tip` to idle work, but only while another landing tree
    /// stays free, so that a landing or tip verification that arrives while the idle work runs
    /// still finds one. Idle work can hold a tree for a long build, and nothing stops it for
    /// a tree. `None` when fewer than two landing trees are free.
    pub fn lease_spare_landing(&self, holder: &str, tip: &Commit) -> Result<Option<TreeLease>> {
        self.lease_landing_keeping(holder, None, tip, 1)
    }

    /// Leases a landing tree at `tip` as [`Trees::lease_landing_keeping`] does, while more than
    /// `keep_free` trees are free, but among free trees prefers the one that built the most of
    /// `products`, nearest the tip, falling back to the tree built nearest the tip.
    ///
    /// A tip round runs several families of checks at once, each in its own landing tree. Given
    /// whichever tree was built nearest the tip, a family that needs the `client` build often got
    /// a tree that had never built it: a tip-class `client` build took 11.9 minutes there,
    /// against 2.2 minutes in a tree that had built it a few commits earlier.
    pub fn lease_landing_for_products(
        &self,
        holder: &str,
        owner: Option<&Handle>,
        tip: &Commit,
        products: &[String],
        keep_free: usize,
    ) -> Result<Option<TreeLease>> {
        self.lease_landing_preferring(holder, owner, tip, keep_free, products)
    }

    /// How many commits apart a build at `built` and `tip` are, counting the commits each has
    /// that the other lacks; `None` when the tree was never built or a commit is unknown.
    ///
    /// Only the commits `tip` had that `built` lacked were counted before. A tree built at a
    /// commit newer than `tip` then counted as no distance away, as near as one built at `tip`
    /// itself, though going back recompiles everything the newer commits changed. Culprit
    /// searches and historical attribution lease trees at older commits: on 2026-12-09, five
    /// searches over one range on one machine probed the same commits again in trees up to 48
    /// commits ahead, 600 to 740 CPU-seconds for each probe.
    fn apart(&self, built: Option<&str>, tip: &Commit) -> Option<usize> {
        let built = Commit::new(built?).ok()?;
        ignite_git::refs::commits_apart(&self.inner.config.repo, &built, tip).ok()
    }

    /// Leases the landing tree `owner` already holds, or else the free landing tree built
    /// nearest `tip` if more than `keep_free` are free.
    pub(crate) fn lease_landing_keeping(
        &self,
        holder: &str,
        owner: Option<&Handle>,
        tip: &Commit,
        keep_free: usize,
    ) -> Result<Option<TreeLease>> {
        self.lease_landing_preferring(holder, owner, tip, keep_free, &[])
    }

    /// [`Trees::lease_landing_keeping`], preferring among free trees the one that holds the most
    /// of `products` (see [`Trees::lease_landing_for_products`]).
    fn lease_landing_preferring(
        &self,
        holder: &str,
        owner: Option<&Handle>,
        tip: &Commit,
        keep_free: usize,
        products: &[String],
    ) -> Result<Option<TreeLease>> {
        let kept = {
            let locked = self.lock();
            self.free_dead_owners(&locked)?;
            match owner {
                Some(owner) => Self::owned(&locked, owner, holder)?,
                None => None,
            }
        };
        let held = kept.is_some();
        let (tree, _reset_guard) = match kept {
            Some(tree) => (tree, None),
            None => match self.take_free_landing(holder, owner, tip, keep_free, products)? {
                Some((tree, guard)) => (tree, Some(guard)),
                None => return Ok(None),
            },
        };
        let path = PathBuf::from(self.row(&tree)?.path);
        let branch = park_branch(&tree);
        if held && head::commit_at(&path).as_ref() == Some(tip) {
            return Ok(Some(TreeLease {
                tree,
                path,
                branch,
                at: tip.clone(),
            }));
        }
        if let Err(error) = worktree::reset(&path, &branch, tip, &self.inner.config.keep.get()) {
            let _ = store::release(&self.lock().db, tree.as_str(), None, &self.now());
            return Err(error);
        }
        Ok(Some(TreeLease {
            tree,
            path,
            branch,
            at: tip.clone(),
        }))
    }

    /// Whether a landing that changes `change` builds less at `head` in its ticket tree
    /// `ticket`, whose build matches `built`, than in any free landing tree.
    ///
    /// A landing whose branch was rebased over other commits gated in a landing tree, which
    /// stays near the tip, so that it builds only what the change adds. On 2026-11-19 a
    /// one-card comment change, rebased over commits that touched only another Cargo
    /// workspace, rebuilt 74 crates downstream of the card's crate in a landing tree, while its
    /// ticket tree, where `ignite check` had just built that change, had nothing to rebuild.
    ///
    /// Each tree is measured as [`choice`] measures one for a ticket: first the build
    /// directories the change's files want that the tree lacks, then the files that differ
    /// between the commit its build matches and `head` and that lie in a directory holding one
    /// of those build directories (a commit to another workspace rebuilds nothing the gate
    /// needs). A tie goes to the landing tree, which then moves nearer the tip.
    pub fn ticket_builds_less(
        &self,
        ticket: &TreeId,
        built: &Commit,
        head: &Commit,
        change: &[String],
    ) -> Result<bool> {
        let keep = self.inner.config.keep.get();
        let wanted = choice::wanted(&keep, change);
        let roots: Vec<&str> = wanted
            .iter()
            .map(|dir| dir.rsplit_once('/').map_or("", |(parent, _)| parent))
            .collect();
        let cost = |path: &Path, base: Option<&str>| {
            let changed = base
                .and_then(|base| Commit::new(base).ok())
                .and_then(|base| changed::between(&self.inner.config.repo, &base, head).ok())
                .map_or(usize::MAX, |files| {
                    files
                        .iter()
                        .filter(|file| roots.iter().any(|root| choice::within(file, root)))
                        .count()
                });
            (choice::missing(path, &wanted), changed)
        };
        let (root, rows) = {
            let locked = self.lock();
            (
                self.root_in(&locked.db),
                store::all(&locked.db).map_err(|e| store_error(&e))?,
            )
        };
        let best = rows
            .iter()
            .filter(|row| {
                row.kind == Kind::Landing.as_str()
                    && row.state == store::State::Free.as_str()
                    && self.inner.config.uses(&root, row)
            })
            .map(|row| cost(Path::new(&row.path), row.built_commit.as_deref()))
            .min();
        let own = cost(Path::new(&self.row(ticket)?.path), Some(built.as_str()));
        Ok(best.is_some_and(|best| own < best))
    }

    /// The commit `tree`'s builds match, for a landing gating its ticket: the commit of its
    /// most recent held build, else the commit the tree row records (see
    /// [`Trees::record_build`]); `None` when neither is known.
    ///
    /// The row's commit moves only when a lease prebuilds a tree or a landing frees one, so for
    /// a ticket tree it stays at the commit the ticket started from while its checks build the
    /// change. Each held build records the commit its tree had checked out (see
    /// `crate::build::store`), which is the nearest record of what the tree last built.
    pub fn ticket_built(&self, tree: &TreeId) -> Result<Option<Commit>> {
        let locked = self.lock();
        let held = builds::all(&locked.db).map_err(|e| store_error(&e))?;
        let newest = held
            .iter()
            .filter(|build| build.tree == tree.as_str() && build.outcome == builds::HELD)
            .filter_map(|build| {
                let at = ignite_core::time::Timestamp::parse(&build.updated_at).ok()?;
                Some((at, build.built_commit.as_deref()?))
            })
            .max_by_key(|(at, _)| *at)
            .map(|(_, commit)| commit.to_owned());
        let recorded = match newest {
            Some(commit) => Some(commit),
            None => store::get(&locked.db, tree.as_str())
                .map_err(|e| store_error(&e))?
                .and_then(|row| row.built_commit),
        };
        Ok(recorded.and_then(|commit| Commit::new(commit).ok()))
    }

    /// The landing tree `owner` holds for `holder`, if any: one a previous daemon leased to the
    /// verb that this daemon runs again under the same handle, or one a verb process asks for
    /// again after a restart cut its call off. The holder must match as well, because one verb
    /// can hold several landing trees at once: a tip round runs several families at once, each
    /// in its own tree under its own holder, and matching on the owner alone gave the second
    /// family the first family's tree.
    fn owned(locked: &Locked, owner: &Handle, holder: &str) -> Result<Option<TreeId>> {
        let rows = store::all(&locked.db).map_err(|e| store_error(&e))?;
        rows.into_iter()
            .find(|row| {
                row.state == store::State::Landing.as_str()
                    && row.owner.as_deref() == Some(owner.as_str())
                    && row.ticket.as_deref() == Some(holder)
            })
            .map(|row| TreeId::new(row.id).map_err(|e| Error::Invalid(e.to_string())))
            .transpose()
    }

    /// Picks the free landing tree that holds the most of `products`, then the one whose builds
    /// of them lie nearest `tip`, then the one built nearest `tip`, if more than `keep_free` are
    /// free, and marks it landing for `holder` and `owner`.
    fn take_free_landing(
        &self,
        holder: &str,
        owner: Option<&Handle>,
        tip: &Commit,
        keep_free: usize,
        products: &[String],
    ) -> Result<Option<(TreeId, File)>> {
        let locked = self.lock();
        let rows = store::all(&locked.db).map_err(|e| store_error(&e))?;
        let root = self.root_in(&locked.db);
        let mut free: Vec<_> = rows
            .iter()
            .filter(|row| {
                row.kind == Kind::Landing.as_str()
                    && row.state == store::State::Free.as_str()
                    && self.inner.config.uses(&root, row)
            })
            .collect();
        if free.len() <= keep_free {
            return Ok(None);
        }
        let held = if products.is_empty() {
            Vec::new()
        } else {
            builds::all(&locked.db).map_err(|e| store_error(&e))?
        };
        let mut distances: HashMap<Option<String>, usize> = HashMap::new();
        let mut distance = |built: Option<&str>| {
            *distances
                .entry(built.map(str::to_owned))
                .or_insert_with(|| self.apart(built, tip).unwrap_or(usize::MAX))
        };
        free.sort_by_cached_key(|row| {
            let tree = distance(row.built_commit.as_deref());
            let mut missing = 0;
            let mut behind = 0usize;
            for product in products {
                // A tree keeps one row per package set a product was built for, each at the
                // commit it was built at, so the nearest of them says how much the tree has.
                // A row recorded before builds kept their commit counts as built when the
                // tree last built.
                let nearest = held
                    .iter()
                    .filter(|build| {
                        build.tree == row.id
                            && build.product == *product
                            && build.outcome == builds::HELD
                    })
                    .map(|build| {
                        distance(
                            build
                                .built_commit
                                .as_deref()
                                .or(row.built_commit.as_deref()),
                        )
                    })
                    .min();
                match nearest {
                    Some(apart) => behind = behind.saturating_add(apart),
                    None => missing += 1,
                }
            }
            (missing, behind, tree)
        });
        let idle_can_take_slot =
            holder != crate::idle::LANDING_HOLDER || self.idle_can_take_slot(&locked, &rows);
        let mut ready = 0;
        let mut chosen = None;
        for row in free {
            if let Some(guard) = self.landing_reset_guard(&locked, row)? {
                ready += 1;
                if idle_can_take_slot || !self.occupied(&locked, row) {
                    chosen.get_or_insert((row, guard));
                }
                if chosen.is_some() && ready > keep_free {
                    break;
                }
            }
        }
        let Some((row, guard)) = chosen.filter(|_| ready > keep_free) else {
            return Ok(None);
        };
        let now = self.now();
        let leased = store::lease(
            &locked.db,
            &row.id,
            store::State::Landing,
            Some(holder),
            None,
            None,
            &now,
        )
        .map_err(|e| store_error(&e))?;
        if !leased {
            return Ok(None);
        }
        if let Some(owner) = owner {
            store::set_owner(&locked.db, &row.id, owner.as_str()).map_err(|e| store_error(&e))?;
        }
        Ok(Some((super::disk::id_of(row)?, guard)))
    }

    /// A verb stopped while waiting for cleanup can release its lease even while
    /// another process still uses the tree. Keep the next checkout reset behind
    /// the same protections as build output cleanup.
    fn landing_reset_guard(
        &self,
        locked: &Locked,
        row: &ignite_store::local::rows::Tree,
    ) -> Result<Option<File>> {
        let path = Path::new(&row.path);
        let id = super::disk::id_of(row)?;
        if Self::has_build_slot(locked, &id)
            || super::Seeding::involves(path)
            || Self::legacy_command_in(locked, path)
        {
            return Ok(None);
        }
        let guard = super::slots::try_exclusive(path)?;
        if guard.is_some() && self.tree_processes_clear(&id, path)? {
            Ok(guard)
        } else {
            Ok(None)
        }
    }

    /// Frees every landing tree whose owner finished without freeing it, such as a verb that a
    /// restarted daemon kept a tree for but then ended `incomplete`, or one run again that
    /// finished without asking for a landing tree. The next lease resets the tree.
    pub(super) fn free_dead_owners(&self, locked: &Locked) -> Result<()> {
        let rows = store::all(&locked.db).map_err(|e| store_error(&e))?;
        for row in rows {
            let Some(owner) = row.owner.as_deref() else {
                continue;
            };
            if row.state == store::State::Landing.as_str() && !owner_alive(&locked.db, owner) {
                let _guard = if row.ticket.as_deref() == Some(crate::idle::LANDING_HOLDER) {
                    let Some(guard) = self.landing_reset_guard(locked, &row)? else {
                        continue;
                    };
                    Some(guard)
                } else {
                    // Commands its owner left may still run there; end them before the next reset.
                    let ended = Self::end_processes(Path::new(&row.path), None)?;
                    if !ended.is_empty() {
                        eprintln!(
                            "ignite: ended {} process(es) {owner} left in {}",
                            ended.len(),
                            row.id
                        );
                    }
                    None
                };
                eprintln!(
                    "ignite: freeing landing tree {}: {owner} finished without freeing it",
                    row.id
                );
                store::release(&locked.db, &row.id, None, &self.now())
                    .map_err(|e| store_error(&e))?;
            }
        }
        Ok(())
    }

    /// Names the ticket a leased ticket tree holds, keeping its branch: the hub numbers an ad
    /// hoc ticket only when it files it, after the tree was leased under a placeholder.
    pub fn set_ticket(&self, tree: &TreeId, ticket: &TicketId) -> Result<()> {
        store::set_ticket(&self.lock().db, tree.as_str(), ticket.as_str())
            .map_err(|e| store_error(&e))?;
        Ok(())
    }

    /// Frees a landing tree; `built_at` is the commit its builds now match, if it built.
    pub fn release_landing(&self, tree: &TreeId, built_at: Option<&Commit>) -> Result<()> {
        let row = self.row(tree)?;
        if row.state != store::State::Landing.as_str() {
            return Err(Error::Conflict(format!(
                "tree {tree} is {}, not landing",
                row.state
            )));
        }
        store::release(
            &self.lock().db,
            tree.as_str(),
            built_at.map(Commit::as_str),
            &self.now(),
        )
        .map_err(|e| store_error(&e))?;
        Ok(())
    }
}
