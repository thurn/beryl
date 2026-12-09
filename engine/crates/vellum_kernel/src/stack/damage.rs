//! The announced damage shares of stack entries that needed a choice.
//!
//! Implements: none. Stores choices made under CR 601.2d.

use super::{StackEntry, TARGETS, TargetPlace};
use crate::fixed::Full;
use crate::layout::{Layout, Queue, Small, TargetRow};
use crate::relayout::Relayout;
use crate::state::State;
use crate::table::{Capability, GameTable};

/// A share by target place. A zero denotes a share forced by the remaining damage.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DamageShares<L: Layout = Small>(L::TargetRow<u8, TARGETS>);

impl<L: Layout> Default for DamageShares<L> {
    #[inline]
    fn default() -> Self {
        Self(L::TargetRow::empty())
    }
}

impl Copy for DamageShares<Small> {}

impl<L: Layout> DamageShares<L> {
    /// The chosen share, or zero when the amount was forced.
    #[inline]
    pub fn get(&self, place: TargetPlace) -> u8 {
        self.0.as_slice().get(place.index()).copied().unwrap_or(0)
    }

    /// Records a positive share at `place`.
    pub fn record(&mut self, place: TargetPlace, amount: u8) {
        debug_assert!(amount > 0, "an announced share is positive");
        *self.0.at_mut(place.index()) = amount;
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.as_slice().iter().all(|&share| share == 0)
    }

    pub(crate) fn relayout<M: Layout>(&self) -> DamageShares<M> {
        let mut shares = DamageShares::default();
        for (i, &amount) in self.0.as_slice().iter().enumerate() {
            if amount != 0 {
                shares.record(TargetPlace::new(i), amount);
            }
        }
        shares
    }
}

pub(crate) const STACK_DAMAGE_ROWS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct StackDamage<L: Layout> {
    pub(crate) position: usize,
    pub(crate) shares: DamageShares<L>,
}

impl Copy for StackDamage<Small> {}

impl<L: Layout> Relayout for StackDamage<L> {
    type In<M: Layout> = StackDamage<M>;

    fn relayout<M: Layout>(&self) -> StackDamage<M> {
        StackDamage {
            position: self.position,
            shares: self.shares.relayout(),
        }
    }
}

impl<L: Layout> State<L> {
    /// The announced shares of the entry at `position`, counted from the bottom.
    pub fn stack_damage_shares(&self, position: usize) -> DamageShares<L> {
        self.stack_damage
            .iter()
            .find(|row| row.position == position)
            .map_or_else(DamageShares::default, |row| row.shares.clone())
    }

    /// Records one announced share of the top entry (see CR 601.2d).
    pub fn announce_damage_share(&mut self, place: TargetPlace, amount: u8) -> Result<(), Full> {
        let position = self.stack.len() - 1;
        debug_assert!(place.index() < self.stack.as_slice()[position].targets.len());
        if let Some(row) = self.stack_damage.as_mut_slice().last_mut()
            && row.position == position
        {
            row.shares.record(place, amount);
            return Ok(());
        }
        let mut shares = DamageShares::default();
        shares.record(place, amount);
        self.keep_stack_damage(shares)
    }

    /// Records the original's shares for a copy just put on the stack (see CR 707.10).
    pub fn keep_stack_damage(&mut self, shares: DamageShares<L>) -> Result<(), Full> {
        if !shares.is_empty() {
            let position = self.stack.len() - 1;
            debug_assert!(
                self.stack_damage
                    .as_slice()
                    .last()
                    .is_none_or(|row| row.position < position)
            );
            self.stack_damage.push(StackDamage { position, shares })?;
        }
        Ok(())
    }

    /// Takes the top entry and its announced shares for resolution (see CR 601.2d).
    /// The caller has already checked that there is an entry to resolve.
    #[inline]
    pub fn pop_resolving_entry(&mut self, t: &GameTable) -> (StackEntry<L>, DamageShares<L>) {
        let entry = self.stack.pop().expect("a stack entry to resolve");
        let shares = if t.can(Capability::DividesDamage) {
            self.take_top_damage()
        } else {
            DamageShares::default()
        };
        (entry, shares)
    }

    /// After popping the top entry, takes its row if it had one.
    #[cold]
    #[inline(never)]
    pub(super) fn take_top_damage(&mut self) -> DamageShares<L> {
        if self
            .stack_damage
            .as_slice()
            .last()
            .is_some_and(|row| row.position == self.stack.len())
        {
            self.stack_damage
                .pop()
                .expect("the top entry's damage shares")
                .shares
        } else {
            DamageShares::default()
        }
    }

    /// Removes the row at `position` and moves those above it down with their entries.
    pub(super) fn remove_stack_damage(&mut self, position: usize) -> DamageShares<L> {
        let first = self
            .stack_damage
            .as_slice()
            .partition_point(|row| row.position < position);
        let shares = if self
            .stack_damage
            .as_slice()
            .get(first)
            .is_some_and(|row| row.position == position)
        {
            self.stack_damage.remove(first).shares
        } else {
            DamageShares::default()
        };
        for row in &mut self.stack_damage.as_mut_slice()[first..] {
            row.position -= 1;
        }
        shares
    }
}
