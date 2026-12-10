//! A cost reduced by another cost's mana, as power-up's is by its permanent's mana cost.

use super::{Hybrid, ManaCost};

impl ManaCost {
    /// This cost reduced by the mana of `by`, as a power-up ability's cost is by its
    /// permanent's mana cost ([CR 702.193b]): "Generic mana in the permanent's mana cost
    /// reduces generic mana in the cost to activate its power-up ability. Colored and
    /// colorless mana in the permanent's mana cost reduces mana of the same type, and any
    /// excess reduces that much generic mana." A symbol the cost has none of reduces generic
    /// mana ([CR 118.7b]): "If a cost is reduced by an amount of colored or colorless mana, but
    /// the cost doesn't require mana of that type, the cost is reduced by that amount of
    /// generic mana." A hybrid symbol of `by` reduces a symbol of its own pair, else one of
    /// either color, else one generic mana: the half the payer would choose ([CR 118.7e]).
    /// Nothing goes below zero, and `by`'s X counts as nothing. The X of this cost stays.
    ///
    /// [CR 702.193b]: https://yawgatog.com/resources/magic-rules/#R702193b
    /// [CR 118.7b]: https://yawgatog.com/resources/magic-rules/#R1187b
    /// [CR 118.7e]: https://yawgatog.com/resources/magic-rules/#R1187e
    #[must_use]
    pub fn reduced_by(self, by: &ManaCost) -> ManaCost {
        let mut cost = self;
        let mut excess = u32::from(by.generic);
        for (have, &less) in cost.symbols.iter_mut().zip(&by.symbols) {
            let taken = (*have).min(less);
            *have -= taken;
            excess += u32::from(less - taken);
        }
        for (pair, n) in by.hybrid.pairs() {
            for _ in 0..n {
                if Hybrid::pair(pair).is_some_and(|i| cost.hybrid.count(i) > 0) {
                    cost.hybrid = cost.hybrid.without_one(pair);
                } else if let Some(color) =
                    (0..5).find(|&c| pair & (1 << c) != 0 && cost.symbols[c] > 0)
                {
                    cost.symbols[color] -= 1;
                } else {
                    excess += 1;
                }
            }
        }
        cost.generic = u8::try_from(u32::from(cost.generic).saturating_sub(excess)).unwrap_or(0);
        let colored: u32 = cost.symbols[..5].iter().map(|&n| u32::from(n)).sum();
        if u32::from(cost.hybrid.phyrexian()) > colored {
            cost.hybrid = cost
                .hybrid
                .with_phyrexian(u8::try_from(colored).unwrap_or(u8::MAX));
        }
        cost
    }
}

#[cfg(test)]
mod tests {
    use super::super::mana;

    #[test]
    fn colored_mana_reduces_its_own_symbols_and_then_generic() {
        assert_eq!(mana("{5}{R}").reduced_by(&mana("{2}{R}")), mana("{3}"));
        assert_eq!(mana("{5}{U}").reduced_by(&mana("{R}{R}")), mana("{3}{U}"));
        assert_eq!(mana("{1}{C}").reduced_by(&mana("{C}{C}")), mana(""));
    }

    #[test]
    fn hybrid_mana_reduces_its_pair_then_either_color_then_generic() {
        assert_eq!(mana("{4}{G/U}").reduced_by(&mana("{3}{G/U}")), mana("{1}"));
        assert_eq!(mana("{4}{U}").reduced_by(&mana("{G/U}")), mana("{4}"));
        assert_eq!(mana("{4}{W}").reduced_by(&mana("{G/U}")), mana("{3}{W}"));
    }

    #[test]
    fn nothing_goes_below_zero() {
        assert_eq!(mana("{1}").reduced_by(&mana("{7}{B}{B}")), mana(""));
        assert_eq!(mana("{X}{R}").reduced_by(&mana("{2}{R}")), mana("{X}"));
    }
}
