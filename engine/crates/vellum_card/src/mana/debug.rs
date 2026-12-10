//! How a mana cost prints for debugging.

use super::{HybridCounts as _, ManaCost, SymbolCount};

/// Every field, but `hybrid` only where the cost has a hybrid symbol and `phyrexian` only
/// where it has a Phyrexian one: a cost of neither prints as it did before costs held them,
/// which names of mutants and test expectations quote.
impl<N: std::fmt::Debug, S: SymbolCount> std::fmt::Debug for ManaCost<N, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ManaCost");
        d.field("generic", &self.generic)
            .field("symbols", &self.symbols)
            .field("x", &self.x);
        if self.hybrid.has_pairs() {
            d.field("hybrid", &self.hybrid);
        }
        if self.phyrexian() > 0 {
            d.field("phyrexian", &self.phyrexian());
        }
        d.finish()
    }
}
