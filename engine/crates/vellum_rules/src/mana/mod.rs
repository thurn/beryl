//! Mana: mana abilities, the payability prefilter and the payment solver (architecture §10,
//! decision D7).
//!
//! Implements: CR 106.4
//!
//! [CR 106.4](https://yawgatog.com/resources/magic-rules/#R1064): "When an effect instructs a
//! player to add mana, that mana goes into a player's mana pool. From there, it can be used to
//! pay costs immediately, or it can stay in the player's mana pool as unspent mana."
//!
//! The solver works over **sources**: permanents whose mana abilities cost only {T} and do
//! nothing but add mana, the lands and rocks implemented, and those whose mana ability costs
//! {T} and sacrificing them, the Treasures. Sources that make the same mana and have no other
//! ability are interchangeable, so they form a **class**, and a plan says how many of each
//! class it taps and how much floating mana of each kind it spends. Plans that leave the same
//! mana floating and sacrifice as many sources differ only in which sources they tap: the
//! solver picks one. Plans that leave different mana floating are a decision, and so is
//! sacrificing more, when it keeps more later costs payable (§10).

mod add;
mod big_pool;
mod changes;
mod colors;
mod hand;
mod limits;
mod lookahead;
mod manual;
mod outlet;
mod pay;
mod pool;
mod printed;
mod priority;
mod production;
mod remembered;
mod rich;
mod solver;
mod sources;
mod units;

#[cfg(doc)]
use crate::card::ManaColor;
use crate::layout::Layout;
#[cfg(doc)]
use crate::layout::Small;
use vellum_card::mana::SymbolCount;

pub use add::add;
pub(crate) use add::{
    add_in_any_combination_instruction, add_instruction, add_of_kind_instruction,
    add_until_end_of_combat_instruction,
    add_of_one_color_instruction, add_product_instruction,
};
pub(crate) use changes::Product as ManaProduct;
pub(crate) use hand::activate as activate_in_hand;
pub use manual::manual_options;
pub use manual::manual_pay;
pub(crate) use manual::{manual_candidates, manual_float};
pub(crate) use outlet::{
    activate_paid as activate_outlet, answer_outlet, outlet_decision, products as outlet_products,
};
pub use pay::activate;
pub use pay::pay;
pub(crate) use pay::pay_from_sources;
pub(crate) use pool::FreeSubstitutes;
pub use pool::Funds;
pub use pool::payable;
pub(crate) use pool::{CastingSources, helps, life_symbols, pay_unit, payable_without_outlets};
pub use printed::{FixedPayment, FixedSource, FixedTap, fixed_payment};
pub use priority::instant_options;
pub use priority::standalone_options;
pub(crate) use priority::{
    activate_chosen, begin_instant, is_instant, is_standalone_activate, mana_price_decision,
    pay_mana_price, waterbend_mana_options,
};
pub(crate) use production::choose_mana_type;
pub use remembered::Paying;
pub(crate) use remembered::{RESTRICTED, Restricted, restricted_sources};
pub(crate) use rich::{Outlet, outlets};
pub use solver::PlanRef;
pub use solver::plans;
pub(crate) use solver::{Plans, plans_accepting};
pub(crate) use sources::colors_available;
pub use sources::mana_contribution;
pub use units::Units;

/// Whether mana of the kinds and amounts of `amounts`, by [`ManaColor`] index, pays `cost`
/// (X already announced): each of its symbols by mana of a kind it accepts, and the generic
/// part by what is left.
pub(crate) fn amounts_pay(
    amounts: [impl vellum_kernel::UnsignedNumber; KINDS],
    cost: crate::card::ManaCost<impl vellum_kernel::UnsignedNumber, impl SymbolCount>,
) -> bool {
    let mut units = units::Units::<i64>::NONE;
    for (k, &n) in amounts.iter().enumerate() {
        units.add(1 << k, n.to_i64());
    }
    units.pays(cost)
}

/// The kinds of mana, W U B R G and C, as [`ManaColor`] indices.
const KINDS: usize = 6;
/// Classes of interchangeable sources one solve considers in [`Small`]; [`crate::Large`] holds
/// any number.
const CLASSES: usize = 16;

/// How many sources of each class a plan taps, an entry per class: in a layout that holds more
/// classes than [`Small`], an entry per slot, as every class has a member.
type Taps<L> = <L as Layout>::Table<u8, CLASSES>;
