//! Whether a total cost can be paid for the entry being cast (see CR 601.2g and CR 601.2h).
//!
//! Implements: none. Reads the payability of costs for the rules declared by the parent module.

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::Layout;
use crate::mana;
use crate::state::{Casting, StackEntry, State};
use crate::table::{Capability, GameTable};
use vellum_kernel::layout::PaymentCost;

use super::super::activation_payment::ActivationPayment;
use super::super::convoke;
use super::super::mana_payment::PermanentCost;
use super::spent_by_entry;

/// What the payability of a cost for the entry being cast reads, found once for the many
/// costs a question tries.
pub(in crate::casting) struct Payability<L: Layout> {
    exclude: Bitboard<L::Slot>,
    paying: mana::Paying<L>,
    other: Option<PermanentCost<L>>,
}

impl<L: Layout> Payability<L> {
    pub(in crate::casting) fn of(
        s: &State<L>,
        t: &GameTable,
        entry: &StackEntry<L>,
    ) -> Payability<L> {
        Payability {
            exclude: spent_by_entry(s, t, entry),
            paying: mana::Paying::entry(s, t, entry),
            other: PermanentCost::of_entry(t, entry),
        }
    }

    /// The same, never spending any of `slots`.
    pub(in crate::casting) fn excluding(mut self, slots: Bitboard<L::Slot>) -> Payability<L> {
        self.exclude |= slots;
        self
    }

    /// Whether the player casting `c` can pay `cost`, counting the creatures and artifacts
    /// convoke and improvise may tap.
    #[inline]
    pub(in crate::casting) fn covers(
        &self,
        s: &State<L>,
        t: &GameTable,
        c: &Casting<L>,
        entry: &StackEntry<L>,
        cost: PaymentCost<L>,
    ) -> Result<bool, Full> {
        if cost.phyrexian() > 0 {
            return self.covers_paying_life(s, t, c, entry, cost);
        }
        if super::super::parts::forbids_mana(t, entry) {
            return convoke::entry_pays(s, t, c, cost);
        }
        let available = match &self.other {
            Some(other) => other.payable(s, t, cost, self.paying)?,
            None => match ActivationPayment::of_entry(s, t, entry, cost) {
                Some(payment) => payment.payable(s, t, cost)?,
                None => mana::payable(s, t, c.player, cost, self.exclude, self.paying)?,
            },
        };
        Ok(
            available
                || (t.can(Capability::PaysWithObjects) && convoke::entry_pays(s, t, c, cost)?),
        )
    }

    /// [`Payability::covers`] for a cost whose Phyrexian symbols are not yet chosen, as X is
    /// announced: payable if it is once some of them, as many as the player's life allows, are
    /// paid with 2 life each (see CR 107.4f).
    #[cold]
    #[inline(never)]
    fn covers_paying_life(
        &self,
        s: &State<L>,
        t: &GameTable,
        c: &Casting<L>,
        entry: &StackEntry<L>,
        cost: PaymentCost<L>,
    ) -> Result<bool, Full> {
        for life in 0..=mana::life_symbols(s, t, c.player, cost.phyrexian()) {
            if self.covers(s, t, c, entry, cost.paying_life(life))? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
