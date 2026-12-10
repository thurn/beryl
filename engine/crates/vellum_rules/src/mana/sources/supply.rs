//! What a player's sources and pool add up to: the units of mana they could pay with, and
//! whether those pay a cost.
//!
//! Implements: none. Counts the mana the sources found by `Sources::of` make.

use vellum_card::mana::SymbolCount;

use crate::card::ManaCost;
use crate::layout::{Layout, Queue as _, Table as _, UnsignedNumber};

use super::super::units::{Either, Supply};
use super::super::{KINDS, Taps};
use super::{Sources, capacity};

impl<L: Layout> Sources<L> {
    /// The units from the pool, untapped sources, and eligible mana that remembers.
    #[inline]
    pub(in crate::mana) fn units(&self, pool: [L::Mana; KINDS], tapped: &Taps<L>) -> Supply<L> {
        if self.has_memory() {
            return self.units_left(pool, tapped, 0);
        }
        let mut u = Supply::<L>::NONE;
        for (k, &n) in pool.iter().enumerate() {
            u.add(1 << k, L::mana_supply(n));
        }
        for (c, &taps) in self.classes().iter().zip(tapped.iter()) {
            let amount = u16::from(c.amount) * u16::from(c.count() - taps);
            u.add(c.kinds, amount.into());
        }
        u
    }

    /// [`Sources::units`], excluding the remembered mana marked in `spent`. Untapped sources
    /// with twin classes use [`capacity`].
    #[inline]
    pub(in crate::mana) fn units_left(
        &self,
        pool: [L::Mana; KINDS],
        tapped: &Taps<L>,
        spent: u8,
    ) -> Supply<L> {
        let mut u = Supply::<L>::NONE;
        for (k, &n) in pool.iter().enumerate() {
            u.add(1 << k, L::mana_supply(n));
        }
        self.restricted_units(&mut u, tapped, spent, None);
        u
    }

    /// Whether `pool` and these sources, with the taps in `tapped` spent, pay `cost`:
    /// [`Sources::units`], and where those say no, each way of tapping the sources whose two
    /// mana abilities [`capacity`] cannot count together ([`Units::pays_with_either`]).
    ///
    /// [`Units::pays_with_either`]: super::units::Units::pays_with_either
    #[inline]
    pub(in crate::mana) fn pays(
        &self,
        pool: [L::Mana; KINDS],
        tapped: &Taps<L>,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    ) -> bool {
        self.units(pool, tapped).pays(cost) || (self.memory && self.pays_split(pool, tapped, cost))
    }

    /// [`Sources::pays`] once the units say no.
    #[cold]
    #[inline(never)]
    fn pays_split(
        &self,
        pool: [L::Mana; KINDS],
        tapped: &Taps<L>,
        cost: ManaCost<impl UnsignedNumber, impl SymbolCount>,
    ) -> bool {
        let mut u = Supply::<L>::from_pool::<L>(&pool);
        let mut either = Vec::new();
        self.restricted_units(&mut u, tapped, 0, Some(&mut either));
        !either.is_empty() && u.pays_with_either(&either, cost)
    }

    /// [`Sources::units_left`] where a class is restricted or the pool holds mana that remembers.
    #[cold]
    #[inline(never)]
    /// With `either`, a source whose twin classes [`capacity`] cannot count together goes there
    /// instead of into `u`.
    fn restricted_units(
        &self,
        u: &mut Supply<L>,
        tapped: &Taps<L>,
        spent: u8,
        mut either: Option<&mut Vec<Either>>,
    ) {
        if !self.remembered.is_empty() {
            for (i, &(_, kind, _)) in self.remembered().iter().enumerate() {
                if spent & (1 << i) == 0 {
                    u.add(1 << kind, 1_u8.into());
                }
            }
        }
        let classes = self.classes();
        for (c, &taps) in classes.iter().zip(tapped.iter()) {
            if c.is_twin() {
                continue;
            }
            let (kinds, amount, left) = if let Some(twin) = c.twin() {
                let other = &classes[usize::from(twin)];
                // Remaining untapped sources in this class; saturating at 0 means none left.
                let left = c
                    .count()
                    .saturating_sub(taps)
                    .saturating_sub(tapped[usize::from(twin)]);
                if let Some(either) = either.as_deref_mut()
                    && c.kinds != other.kinds
                    && c.amount != other.amount
                {
                    if left > 0 {
                        either.push(Either {
                            a: (c.kinds, c.amount),
                            b: (other.kinds, other.amount),
                            count: left,
                        });
                    }
                    continue;
                }
                let (kinds, amount) =
                    capacity(c.kinds, c.amount, Some((other.kinds, other.amount)));
                (kinds, amount, left)
            } else {
                (c.kinds, c.amount, c.count() - taps)
            };
            if left > 0 {
                u.add(kinds, (u16::from(amount) * u16::from(left)).into());
            }
        }
    }
}
