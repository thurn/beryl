//! Symbol storage for printed costs and costs that grow during payment.

use std::fmt::Debug;
use std::hash::Hash;
use std::ops::SubAssign;

use super::{Hybrid, ManaCost};

/// The count of one colored or colorless symbol and its matching hybrid storage.
pub trait SymbolCount:
    Copy
    + Debug
    + Default
    + Ord
    + Hash
    + Send
    + Sync
    + From<u8>
    + Into<u64>
    + TryFrom<u64>
    + SubAssign
    + 'static
{
    const NO_SYMBOLS: Self;
    type Hybrid: HybridCounts;

    fn from_printed<N>(cost: ManaCost<N>) -> ManaCost<N, Self>;
    fn total_symbols<N>(cost: ManaCost<N, Self>) -> u64;
}

impl SymbolCount for u8 {
    const NO_SYMBOLS: Self = 0;
    type Hybrid = Hybrid;

    #[inline]
    fn from_printed<N>(cost: ManaCost<N>) -> ManaCost<N, Self> {
        cost
    }

    #[inline]
    fn total_symbols<N>(cost: ManaCost<N, Self>) -> u64 {
        u64::from(cost.symbol_count())
    }
}

impl SymbolCount for u64 {
    const NO_SYMBOLS: Self = 0;
    type Hybrid = WideHybrid;

    fn from_printed<N>(cost: ManaCost<N>) -> ManaCost<N, Self> {
        cost.try_map_symbols()
            .expect("printed symbols fit in a payment")
    }

    fn total_symbols<N>(cost: ManaCost<N, Self>) -> u64 {
        let single = cost.symbols.into_iter().fold(0, u64::saturating_add);
        single.saturating_add(cost.hybrid.total())
    }
}

/// The hybrid requirements of a mana payment, in the order of [`Hybrid::PAIRS`].
pub trait HybridCounts: Copy + Debug + Eq + Default + Hash + Send + Sync + 'static {
    const MAX_PER_PAIR: u64;
    fn is_empty(self) -> bool;
    fn has_pairs(self) -> bool;
    fn phyrexian(self) -> u8;
    #[must_use]
    fn with_phyrexian(self, count: u8) -> Self;
    fn count(self, pair: usize) -> u64;
    fn try_with_count(self, pair: usize, count: u64) -> Option<Self>;
    fn colors(self) -> u8;
    fn total(self) -> u64;

    fn pairs(self) -> impl Iterator<Item = (u8, u64)> {
        Hybrid::PAIRS
            .into_iter()
            .enumerate()
            .filter_map(move |(index, pair)| {
                let count = self.count(index);
                (count != 0).then_some((pair, count))
            })
    }

    #[must_use]
    fn after_paying(mut self, paid: Hybrid) -> Self {
        for (colors, count) in paid.pairs() {
            let index = Hybrid::pair(colors).expect("a hybrid pair");
            self = self
                .try_with_count(index, self.count(index) - u64::from(count))
                .expect("a smaller count fits");
        }
        self
    }

    #[must_use]
    fn without_one(self, colors: u8) -> Self {
        let index = Hybrid::pair(colors).expect("a hybrid pair");
        self.try_with_count(index, self.count(index) - 1)
            .expect("a smaller count fits")
    }
}

impl HybridCounts for Hybrid {
    const MAX_PER_PAIR: u64 = Hybrid::MOST as u64;

    #[inline]
    fn is_empty(self) -> bool {
        self.is_empty()
    }
    #[inline]
    fn has_pairs(self) -> bool {
        self.has_pairs()
    }
    #[inline]
    fn phyrexian(self) -> u8 {
        self.phyrexian()
    }
    #[inline]
    fn with_phyrexian(self, count: u8) -> Self {
        self.with_phyrexian(count)
    }
    fn count(self, pair: usize) -> u64 {
        u64::from(self.count(pair))
    }
    fn try_with_count(self, pair: usize, count: u64) -> Option<Self> {
        let count = u8::try_from(count).ok()?;
        (count <= Self::MOST).then(|| self.with_count(pair, count))
    }
    #[inline]
    fn colors(self) -> u8 {
        self.colors()
    }
    #[inline]
    fn total(self) -> u64 {
        u64::from(self.total_cold())
    }

    fn pairs(self) -> impl Iterator<Item = (u8, u64)> {
        self.pairs().map(|(pair, count)| (pair, u64::from(count)))
    }

    fn after_paying(self, paid: Hybrid) -> Self {
        self.after_paying(paid)
    }

    fn without_one(self, colors: u8) -> Self {
        self.without_one(colors)
    }
}

/// A payment may require more hybrid symbols than a printed cost holds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct WideHybrid {
    counts: [u64; 10],
    phyrexian: u8,
}

impl HybridCounts for WideHybrid {
    const MAX_PER_PAIR: u64 = u64::MAX;

    fn is_empty(self) -> bool {
        self.phyrexian == 0 && !self.has_pairs()
    }
    fn has_pairs(self) -> bool {
        // An OR of the counts, not `!= [0; 10]`, which compiles to a call to `bcmp` that
        // musl runs a byte at a time: the rich mana solver asks this of every plan it walks.
        self.counts.iter().fold(0, |any, &n| any | n) != 0
    }
    fn phyrexian(self) -> u8 {
        self.phyrexian
    }
    fn with_phyrexian(mut self, count: u8) -> Self {
        self.phyrexian = count;
        self
    }
    fn count(self, pair: usize) -> u64 {
        self.counts[pair]
    }
    fn try_with_count(mut self, pair: usize, count: u64) -> Option<Self> {
        self.counts[pair] = count;
        Some(self)
    }
    fn colors(self) -> u8 {
        self.pairs().fold(0, |colors, (pair, _)| colors | pair)
    }
    fn total(self) -> u64 {
        self.counts.into_iter().fold(0, u64::saturating_add)
    }
}

impl<N, S: SymbolCount> ManaCost<N, S> {
    /// Converts a payment's symbols between layouts, checking that every count fits.
    pub fn try_map_symbols<T: SymbolCount + TryFrom<u64>>(self) -> Option<ManaCost<N, T>> {
        let mut symbols = [T::NO_SYMBOLS; 6];
        for (dest, from) in symbols.iter_mut().zip(self.symbols) {
            *dest = T::try_from(from.into()).ok()?;
        }
        let mut hybrid = T::Hybrid::default().with_phyrexian(self.phyrexian());
        if self.hybrid.has_pairs() {
            for pair in 0..Hybrid::PAIRS.len() {
                hybrid = hybrid.try_with_count(pair, self.hybrid.count(pair))?;
            }
        }
        Some(ManaCost {
            generic: self.generic,
            symbols,
            x: self.x,
            hybrid,
        })
    }

    /// A compact description for a prompt. The payment itself keeps its exact counts.
    pub fn prompt_cost(self) -> ManaCost
    where
        N: Into<u64>,
    {
        let clamp = |n| u8::try_from(n).unwrap_or(u8::MAX);
        let mut hybrid = Hybrid::NONE.with_phyrexian(self.phyrexian());
        if self.hybrid.has_pairs() {
            for pair in 0..Hybrid::PAIRS.len() {
                hybrid = hybrid.with_count(pair, clamp(self.hybrid.count(pair)));
            }
        }
        ManaCost {
            generic: clamp(self.generic.into()),
            symbols: self.symbols.map(|n| clamp(n.into())),
            x: self.x,
            hybrid,
        }
    }
}
