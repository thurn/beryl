//! Build trees in maps for the landing tests ([`TestTrees`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ignite_core::ids::{Commit, TicketId, TreeId};
use ignite_core::traits::Result;

use super::TestGit;
use crate::land::env::{GateTree, LandTrees, TicketTree};

/// Ticket trees in a map, and free landing trees in a list.
#[derive(Default)]
pub struct TestTrees {
    pub git: Arc<TestGit>,
    pub tickets: Mutex<HashMap<TreeId, TicketTree>>,
    pub branches: Mutex<HashMap<PathBuf, String>>,
    pub uncommitted: Mutex<HashMap<PathBuf, Vec<String>>>,
    pub landing: Mutex<Vec<GateTree>>,
    /// The landing trees leased, by holder: a holder asking again gets its tree back, as a
    /// landing's handle does from the machine's trees.
    pub held: Mutex<Vec<(String, GateTree)>>,
    /// Every landing tree taken from the free list, in order.
    pub leased: Mutex<Vec<TreeId>>,
    pub released: Mutex<Vec<TreeId>>,
    pub deleted: Mutex<Vec<TicketId>>,
    /// What [`LandTrees::ticket_builds_less`] answers.
    pub ticket_builds_less: std::sync::atomic::AtomicBool,
    /// The commit each [`LandTrees::ticket_builds_less`] call took the ticket tree's build to
    /// match, in order.
    pub measured: Mutex<Vec<Option<Commit>>>,
    /// What [`LandTrees::ticket_built`] answers, by ticket tree.
    pub ticket_built: Mutex<HashMap<TreeId, Commit>>,
    /// Each landing tree freed, with the commit recorded as its build.
    pub freed: Mutex<Vec<(TreeId, Option<Commit>)>>,
    /// Each [`LandTrees::seed_for_gate`] call: the tree, the commit its build matches and the
    /// commit the gate judges.
    pub seeds: Mutex<Vec<(TreeId, Commit, Commit)>>,
    /// The products each lease asked for, in order: empty for a lease that named none.
    pub products: Mutex<Vec<Vec<String>>>,
}

impl LandTrees for TestTrees {
    fn ticket_tree(&self, tree: &TreeId) -> Result<Option<TicketTree>> {
        Ok(self.tickets.lock().unwrap().get(tree).cloned())
    }
    fn branch(&self, path: &Path) -> Result<Option<String>> {
        if let Some(branch) = self.branches.lock().unwrap().get(path) {
            return Ok(Some(branch.clone()));
        }
        let tickets = self.tickets.lock().unwrap();
        Ok(tickets
            .values()
            .find(|t| t.path == path)
            .and_then(|t| t.branch.clone()))
    }
    fn head(&self, path: &Path) -> Result<Commit> {
        Ok(self.git.repo.lock().unwrap().checked_out[path].clone())
    }
    fn uncommitted(&self, path: &Path) -> Result<Vec<String>> {
        let uncommitted = self.uncommitted.lock().unwrap();
        Ok(uncommitted.get(path).cloned().unwrap_or_default())
    }
    fn commits(&self, _path: &Path, _from: &Commit, to: &Commit) -> Result<Vec<Commit>> {
        Ok(vec![to.clone()])
    }
    fn commit_paths(
        &self,
        _path: &Path,
        from: &Commit,
        to: &Commit,
    ) -> Result<Vec<ignite_git::changed::CommitPaths>> {
        self.git.commit_paths(from, to)
    }
    fn subjects(&self, _path: &Path, _from: &Commit, to: &Commit) -> Result<Vec<String>> {
        Ok(vec![format!("subject of {to}")])
    }
    fn is_ancestor(&self, _path: &Path, ancestor: &Commit, _descendant: &Commit) -> Result<bool> {
        // The integration branch is linear, so its history is the commits that reached it.
        Ok(self.git.repo.lock().unwrap().history.contains(ancestor))
    }
    fn lease_landing_keeping(
        &self,
        holder: &str,
        at: &Commit,
        keep_free: usize,
    ) -> Result<Option<GateTree>> {
        let mut held = self.held.lock().unwrap();
        let kept = held
            .iter()
            .find(|(h, _)| h == holder)
            .map(|(_, t)| t.clone());
        let tree = kept.or_else(|| {
            let mut free = self.landing.lock().unwrap();
            if free.len() <= keep_free {
                return None;
            }
            let tree = free.pop();
            if let Some(tree) = &tree {
                held.push((holder.to_owned(), tree.clone()));
                self.leased.lock().unwrap().push(tree.tree.clone());
            }
            tree
        });
        if let Some(tree) = &tree {
            self.git.check_out(&tree.path, at);
        }
        Ok(tree)
    }
    fn lease_landing_for_products_keeping(
        &self,
        holder: &str,
        at: &Commit,
        products: &[String],
        keep_free: usize,
    ) -> Result<Option<GateTree>> {
        self.products.lock().unwrap().push(products.to_vec());
        self.lease_landing_keeping(holder, at, keep_free)
    }
    fn seed_for_gate(&self, tree: &TreeId, built: &Commit, at: &Commit) -> Option<String> {
        let mut seeds = self.seeds.lock().unwrap();
        seeds.push((tree.clone(), built.clone(), at.clone()));
        None
    }
    fn ticket_built(&self, tree: &TreeId) -> Result<Option<Commit>> {
        Ok(self.ticket_built.lock().unwrap().get(tree).cloned())
    }
    fn release_landing(&self, tree: &TreeId, built_at: Option<&Commit>) -> Result<()> {
        let freed = (tree.clone(), built_at.cloned());
        self.freed.lock().unwrap().push(freed);
        self.held.lock().unwrap().retain(|(_, t)| t.tree != *tree);
        self.landing.lock().unwrap().push(GateTree {
            tree: tree.clone(),
            // No machine has this root. On Windows a path with no drive is read on the current
            // drive, so `/trees/...` once found a real tree's `ignite.toml` there.
            path: PathBuf::from(format!("/ignite-test-trees/{tree}")),
        });
        Ok(())
    }
    fn ticket_builds_less(
        &self,
        _ticket: &TreeId,
        built: Option<&Commit>,
        _head: &Commit,
        _change: &[String],
    ) -> Result<bool> {
        self.measured.lock().unwrap().push(built.cloned());
        Ok(self
            .ticket_builds_less
            .load(std::sync::atomic::Ordering::SeqCst))
    }
    fn release_ticket(&self, tree: &TreeId, _park_at: &Commit, _caller: Option<u32>) -> Result<()> {
        self.tickets.lock().unwrap().remove(tree);
        self.released.lock().unwrap().push(tree.clone());
        Ok(())
    }
    fn delete_saved(&self, ticket: &TicketId) -> Result<()> {
        self.deleted.lock().unwrap().push(ticket.clone());
        Ok(())
    }
}
