//! The announced damage shares of stack entries that needed a choice.
//!
//! Implements: none. Stores choices made under CR 601.2d.

use super::{StackEntry, TARGETS, TargetPlace};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::state::State;
use crate::table::{Capability, GameTable};

/// A share by target place. A zero denotes a share forced by the remaining damage.
pub type DamageShares = [u8; TARGETS];

pub(crate) const STACK_DAMAGE_ROWS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct StackDamage {
    pub(crate) position: usize,
    pub(crate) shares: DamageShares,
}

impl<L: Layout> State<L> {
    /// The announced shares of the entry at `position`, counted from the bottom.
    pub fn stack_damage_shares(&self, position: usize) -> DamageShares {
        self.stack_damage
            .iter()
            .find(|row| row.position == position)
            .map_or([0; TARGETS], |row| row.shares)
    }

    /// Records one announced share of the top entry (see CR 601.2d).
    pub fn announce_damage_share(&mut self, place: TargetPlace, amount: u8) -> Result<(), Full> {
        let position = self.stack.len() - 1;
        if let Some(row) = self.stack_damage.as_mut_slice().last_mut()
            && row.position == position
        {
            row.shares[place.index()] = amount;
            return Ok(());
        }
        let mut shares = [0; TARGETS];
        shares[place.index()] = amount;
        self.keep_stack_damage(shares)
    }

    /// Records the original's shares for a copy just put on the stack (see CR 707.10).
    pub fn keep_stack_damage(&mut self, shares: DamageShares) -> Result<(), Full> {
        if shares != [0; TARGETS] {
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
    pub fn pop_resolving_entry(&mut self, t: &GameTable) -> (StackEntry<L>, DamageShares) {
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
    pub(super) fn take_top_damage(&mut self) -> DamageShares {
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
            [0; TARGETS]
        }
    }

    /// Removes the row at `position` and moves those above it down with their entries.
    pub(super) fn remove_stack_damage(&mut self, position: usize) -> DamageShares {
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
            [0; TARGETS]
        };
        for row in &mut self.stack_damage.as_mut_slice()[first..] {
            row.position -= 1;
        }
        shares
    }
}
