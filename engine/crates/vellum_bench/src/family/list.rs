//! The present-cost families, from the family files in `vellum_card_names/families`: each file
//! with a `[present-cost]` table is a family here, under the file's name. Adding a family is
//! adding its file (`docs/benchmarking.md`, "The present-cost gate").

use super::Family;

/// Turns `present_cost_families!`'s list into [`Family`] values.
macro_rules! families {
    ($(($id:ident, $name:literal, [$($swap:tt),*], [$([$($card:expr),*]),*])),* $(,)?) => {
        /// Every present-cost family, sorted by name.
        pub const FAMILIES: &[Family] = &[$(
            Family {
                name: $name,
                swaps: &[$($swap),*],
                board_groups: &[$(&[$($card),*]),*],
            }
        ),*];
    };
}

vellum_cards::decks::present_cost_families!(families);
