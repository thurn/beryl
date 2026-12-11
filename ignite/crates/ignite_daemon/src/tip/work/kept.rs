//! The landing tree a tip round keeps leased between its steps at the round's commit.
//!
//! A round lists its checks, runs its build checks, runs the families before `master` moves
//! and reruns cached failures, each under a lease of its own. Each lease used to be freed as
//! soon as its step ended. A landing that started in between took the free tree whose checkout
//! was nearest the tip, which was the tree the round had just built in, and checked out its
//! own commit there. The round's next step then found no free tree that held the round's build,
//! and built the `client` product again in another one. From 2026-12-07 4:30 PM to 2026-12-10
//! 4:30 PM PT, 171 of 611 tip builds of `client` repeated a build of the same commit on the same
//! machine, about 20 core-hours. Landings, idle work and other tip rounds moved the tree in
//! between, or the round's next lease chose another tree. So the first tree a round leases at its
//! own commit stays leased to the round until the round ends, and each later step at that commit
//! runs in it.
//!
//! Work at any other commit, such as a culprit probe or an ancestor's cached listing, frees the
//! kept tree first, so the round does not take two trees where it used to take one. Between
//! its steps the round now holds a tree it used to free, so a landing or idle work arriving
//! then has one fewer to choose from.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ignite_core::ids::{Commit, TreeId};
use ignite_core::traits::Result;

use crate::land::env::LandTrees;

/// The round's commit and the tree kept for it, shared with the [`super::BatchTree`] that hands
/// it back.
#[derive(Clone, Default)]
pub struct RoundTree(Arc<Mutex<Kept>>);

#[derive(Default)]
struct Kept {
    /// The commit of the round under way, or `None` between rounds.
    round: Option<Commit>,
    /// The tree kept for the round, and whether a step is using it now.
    tree: Option<(TreeId, bool)>,
}

impl RoundTree {
    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts keeping the first tree leased at `commit`, freeing a tree kept for an earlier
    /// round.
    pub fn begin(&self, trees: &dyn LandTrees, commit: &Commit) {
        self.end(trees);
        self.lock().round = Some(commit.clone());
    }

    /// Frees the kept tree, or leaves it to the step using it to free when it ends.
    pub fn end(&self, trees: &dyn LandTrees) {
        let freed = {
            let mut kept = self.lock();
            let round = kept.round.take();
            match kept.tree.take() {
                Some((tree, false)) => round.map(|commit| (tree, commit)),
                busy => {
                    kept.tree = busy;
                    None
                }
            }
        };
        if let Some((tree, commit)) = freed {
            release(trees, &tree, &commit);
        }
    }

    /// The kept tree for a step at `commit`, marked in use, when the round keeps one there and
    /// no other step uses it.
    pub fn take(&self, commit: &Commit) -> Option<TreeId> {
        let mut kept = self.lock();
        if kept.round.as_ref() != Some(commit) {
            return None;
        }
        match &mut kept.tree {
            Some((tree, busy)) if !*busy => {
                *busy = true;
                Some(tree.clone())
            }
            _ => None,
        }
    }

    /// Frees the kept tree before a lease at `commit` when that is not the round's commit and
    /// no step uses the tree, so work at another commit can lease it.
    pub fn yield_for(&self, trees: &dyn LandTrees, commit: &Commit) {
        let freed = {
            let mut kept = self.lock();
            if kept.round.as_ref() == Some(commit) {
                return;
            }
            match (&kept.round, &kept.tree) {
                (Some(round), Some((tree, false))) => {
                    let freed = (tree.clone(), round.clone());
                    kept.tree = None;
                    Some(freed)
                }
                _ => None,
            }
        };
        if let Some((tree, round)) = freed {
            release(trees, &tree, &round);
        }
    }

    /// Ends a step's use of `tree` at `commit`. The round keeps the tree when it is the kept one,
    /// or when the round keeps none yet and `commit` is the round's; any other tree is freed.
    pub fn give_back(&self, trees: &dyn LandTrees, tree: &TreeId, commit: &Commit) -> Result<()> {
        {
            let mut kept = self.lock();
            let at_round = kept.round.as_ref() == Some(commit);
            match &mut kept.tree {
                Some((held, busy)) if held == tree => {
                    if at_round {
                        *busy = false;
                        return Ok(());
                    }
                    kept.tree = None;
                }
                None if at_round => {
                    kept.tree = Some((tree.clone(), false));
                    return Ok(());
                }
                _ => {}
            }
        }
        trees.release_landing(tree, Some(commit))
    }

    /// The tree kept now, for tests.
    #[cfg(test)]
    pub fn kept(&self) -> Option<TreeId> {
        self.lock().tree.as_ref().map(|(tree, _)| tree.clone())
    }
}

fn release(trees: &dyn LandTrees, tree: &TreeId, commit: &Commit) {
    if let Err(error) = trees.release_landing(tree, Some(commit)) {
        eprintln!("ignite: cannot release {tree} after a tip round: {error}");
    }
}
