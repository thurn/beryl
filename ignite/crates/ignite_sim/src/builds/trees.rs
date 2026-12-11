//! Build trees: each machine's ticket trees, what each tree has built, and which tree a lease
//! takes.
//!
//! The lease choice models `Trees::take_ticket_tree` in `ignite_daemon/src/trees.rs`
//! (`docs/ignite.md`, "Build trees"), which cannot be called because it reads the tree
//! database and the disk. Among the machine's free trees, a lease that compiles takes the tree
//! whose newest build is nearest the tip (`Trees::distance`: commits between the build and the
//! tip), and any other lease takes the farthest one, keeping the near trees for compiling work.
//! A never-built tree counts as farther than every built one, and ties go to the lower tree ID.
//! With no tree free, a new tree is made while the machine has fewer than its snapshot
//! `tree_slots`; otherwise the lease waits.
//!
//! Assumptions:
//!
//! - The daemon first prefers the tree missing the fewest build directories the change's files
//!   want. Every tree the model has built holds every directory it built, and the trees of one
//!   machine are used for all kinds of change, so that key is left out.
//! - A tree starts empty at the run's start: the snapshot records no tree state, and the
//!   warm-up days build the trees up before the measured window.

use std::collections::BTreeMap;

use crate::events::{CommitId, MachineId, TicketId, TreeId};

/// One build tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub machine: MachineId,
    /// The ticket that holds it, while leased.
    pub leased: Option<TicketId>,
    /// The commit each product was last built at.
    pub built: BTreeMap<String, CommitId>,
}

impl Tree {
    /// The commit of the tree's newest build, which the daemon records as the tree's build.
    pub fn newest(&self) -> Option<CommitId> {
        self.built.values().copied().max()
    }
}

/// Every machine's trees.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trees {
    trees: BTreeMap<TreeId, Tree>,
    /// Tree slots per machine.
    slots: BTreeMap<MachineId, u32>,
}

impl Trees {
    /// No trees yet, with `slots[i]` tree slots on machine `i`.
    pub fn new(slots: &[u32]) -> Self {
        let slots = (0u32..)
            .zip(slots)
            .map(|(i, n)| (MachineId(i), *n))
            .collect();
        Trees {
            trees: BTreeMap::new(),
            slots,
        }
    }

    pub fn get(&self, tree: TreeId) -> Option<&Tree> {
        self.trees.get(&tree)
    }

    /// The trees of `machine`, in ID order.
    pub fn of(&self, machine: MachineId) -> impl Iterator<Item = (TreeId, &Tree)> {
        self.trees
            .iter()
            .filter(move |(_, t)| t.machine == machine)
            .map(|(id, t)| (*id, t))
    }

    /// Leases a tree of `machine` to `ticket` with the staging tip at `tip`, as the module
    /// header says; `None` when every slot holds a leased tree.
    pub fn lease(
        &mut self,
        machine: MachineId,
        ticket: TicketId,
        tip: CommitId,
        compiles: bool,
    ) -> Option<TreeId> {
        let distance = |t: &Tree| {
            t.newest()
                .map_or(u32::MAX, |built| tip.0.saturating_sub(built.0))
        };
        let free = self.of(machine).filter(|(_, t)| t.leased.is_none());
        let chosen = if compiles {
            free.min_by_key(|(id, t)| (distance(t), *id))
        } else {
            free.max_by_key(|(id, t)| (distance(t), std::cmp::Reverse(*id)))
        }
        .map(|(id, _)| id);
        let id = match chosen {
            Some(id) => id,
            None => self.create(machine)?,
        };
        if let Some(tree) = self.trees.get_mut(&id) {
            tree.leased = Some(ticket);
        }
        Some(id)
    }

    /// Frees `tree`, keeping what it built.
    pub fn release(&mut self, tree: TreeId) {
        if let Some(tree) = self.trees.get_mut(&tree) {
            tree.leased = None;
        }
    }

    /// Records that `tree` built `product` at `commit`.
    pub fn built(&mut self, tree: TreeId, product: &str, commit: CommitId) {
        if let Some(tree) = self.trees.get_mut(&tree) {
            tree.built.insert(product.to_owned(), commit);
        }
    }

    /// Makes a new tree on `machine` if it has a slot left.
    fn create(&mut self, machine: MachineId) -> Option<TreeId> {
        let slots = self.slots.get(&machine).copied().unwrap_or(0);
        let held = self.of(machine).count();
        if u32::try_from(held).unwrap_or(u32::MAX) >= slots {
            return None;
        }
        let id = TreeId(self.trees.keys().next_back().map_or(0, |t| t.0 + 1));
        self.trees.insert(
            id,
            Tree {
                machine,
                ..Tree::default()
            },
        );
        Some(id)
    }
}
