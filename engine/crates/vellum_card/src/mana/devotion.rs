//! Devotion: how many of a mana cost's symbols are of some colors.

use super::{Hybrid, ManaCost};
use crate::characteristics::Colors;

/// How many mana symbols of `cost` count toward devotion to `colors` (CR 700.5): "A player's
/// devotion to [color 1] and [color 2] is equal to the number of mana symbols among the mana
/// costs of permanents that player controls that are [color 1], [color 2], or both colors." A
/// symbol counts once if it is of any of the colors, so a hybrid symbol such as {R/W} counts
/// once toward devotion to red and white. A Phyrexian symbol is a symbol of its color, and
/// generic and colorless symbols are of no color. Heliod, Sun-Crowned's and every Theros God's
/// "As long as your devotion to [color] is less than [n]", and Gray Merchant of Asphodel's
/// "where X is your devotion to black".
pub const fn devotion_symbols(cost: ManaCost, colors: Colors) -> u32 {
    let mut symbols = 0_u32;
    let mut color = 0;
    // The five colors of `ManaColor`'s order, W, U, B, R, G, are the low bits of `Colors`.
    while color < 5 {
        if colors.0 & (1 << color) != 0 {
            symbols += cost.symbols[color] as u32;
        }
        color += 1;
    }
    let mut pair = 0;
    while pair < Hybrid::PAIRS.len() {
        if Hybrid::PAIRS[pair] & colors.0 != 0 {
            symbols += cost.hybrid.count(pair) as u32;
        }
        pair += 1;
    }
    symbols
}
