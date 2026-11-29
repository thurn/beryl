//! Payment plans and the priced activations used by some of them.
//!
//! Implements: none. Stores choices for the mana solver.

use std::num::NonZeroUsize;
use std::ops::Deref;

use beryl_kernel::Number as _;

use crate::fixed::Full;
use crate::layout::{Layout, Queue, Small, Table};

use super::super::rich::Sequence;
use super::{KINDS, Taps};

/// One way to pay a cost: the floating mana spent by kind, how many sources of each class
/// are tapped, and the mana left floating afterwards.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Plan<L: Layout = Small> {
    pub(in crate::mana) spend: [L::Mana; KINDS],
    pub(in crate::mana) taps: Taps<L>,
    pub(crate) left: [L::Mana; KINDS],
    /// The mana that remembers it spends, a bit per entry of `Sources::remembered`.
    pub(in crate::mana) remembered: u8,
    /// Index into the containing `Plans`' sequences, when this plan uses one.
    pub(in crate::mana) sequence: Option<NonZeroUsize>,
}

impl<L: Layout> Default for Plan<L> {
    fn default() -> Self {
        Plan {
            spend: [L::Mana::ZERO; KINDS],
            taps: Table::filled(0),
            left: [L::Mana::ZERO; KINDS],
            remembered: 0,
            sequence: None,
        }
    }
}

/// The ordinary plan fields paired with their activation sequence, if any.
#[derive(Clone, Copy)]
pub(crate) struct PlanRef<'a, L: Layout> {
    pub(in crate::mana) plan: &'a Plan<L>,
    pub(in crate::mana) sequence: Option<&'a Sequence<L::Mana>>,
}

impl<'a, L: Layout> PlanRef<'a, L> {
    pub(in crate::mana) fn plain(plan: &'a Plan<L>) -> Self {
        debug_assert!(plan.sequence.is_none());
        Self {
            plan,
            sequence: None,
        }
    }

    pub(in crate::mana) fn resolve(plan: &'a Plan<L>, sequences: &'a [Sequence<L::Mana>]) -> Self {
        let sequence = plan.sequence.map(|key| &sequences[key.get() - 1]);
        Self { plan, sequence }
    }
}

impl<L: Layout> Deref for PlanRef<'_, L> {
    type Target = Plan<L>;

    fn deref(&self) -> &Self::Target {
        self.plan
    }
}

/// The offered plans. Keeping sequences together means the fixed queue copies and drops no
/// heap-owned sequence when a game has only ordinary sources.
pub(crate) struct Plans<L: Layout> {
    pub(in crate::mana) entries: L::Queue<Plan<L>, 64>,
    pub(in crate::mana) sequences: Vec<Sequence<L::Mana>>,
}

impl<L: Layout> Default for Plans<L> {
    fn default() -> Self {
        Self {
            entries: Default::default(),
            sequences: Vec::new(),
        }
    }
}

impl<L: Layout> Plans<L> {
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn get(&self, index: usize) -> Option<PlanRef<'_, L>> {
        self.entries
            .as_slice()
            .get(index)
            .map(|entry| PlanRef::resolve(entry, &self.sequences))
    }

    pub(crate) fn only(&self) -> Option<PlanRef<'_, L>> {
        let [entry] = self.entries.as_slice() else {
            return None;
        };
        Some(PlanRef::resolve(entry, &self.sequences))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = PlanRef<'_, L>> {
        self.entries
            .iter()
            .map(|entry| PlanRef::resolve(entry, &self.sequences))
    }

    pub(in crate::mana) fn push_rich(
        &mut self,
        mut plan: Plan<L>,
        sequence: Sequence<L::Mana>,
    ) -> Result<(), Full> {
        plan.sequence = NonZeroUsize::new(self.sequences.len() + 1);
        self.entries.push(plan)?;
        self.sequences.push(sequence);
        Ok(())
    }

    pub(in crate::mana) fn replace(
        &mut self,
        index: usize,
        mut plan: Plan<L>,
        sequence: Option<Sequence<L::Mana>>,
    ) {
        let entry = &mut self.entries.as_mut_slice()[index];
        plan.sequence = sequence.and_then(|sequence| {
            if let Some(key) = entry.sequence {
                self.sequences[key.get() - 1] = sequence;
                Some(key)
            } else {
                self.sequences.push(sequence);
                NonZeroUsize::new(self.sequences.len())
            }
        });
        *entry = plan;
    }
}
