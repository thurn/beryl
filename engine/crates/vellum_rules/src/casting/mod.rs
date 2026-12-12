//! Casting spells and activating abilities as an explicit machine (architecture §7.4): announce,
//! face, alternative and additional costs, X, targets, total cost, payment plan, payment.
//!
//! Implements: CR 118.3, CR 601, CR 602.2, CR 602.5
//!
//! [CR 601.2](https://yawgatog.com/resources/magic-rules/#R6012): "To cast a spell is to take
//! it from where it is (usually the hand), put it on the stack, and pay its costs, so that it
//! will eventually resolve and have its effect. ... If a player is unable to comply with the
//! requirements of a step listed below while performing that step, the casting of the spell
//! is illegal; the game returns to the moment before the casting of that spell was proposed".
//!
//! Spells that cannot be paid for or targeted are never offered, and every step offers only
//! answers that leave the rest completable, so the machine never has to rewind.

mod activation_payment;
mod adventure;
mod commander;
mod convoke;
pub(crate) mod cost_choice;
mod costs;
mod cycled;
mod delve;
mod disturb;
mod divide;
mod emerge;
pub(crate) mod gift;
mod graveyard;
pub(crate) mod land;
mod legal;
mod mana_payment;
pub(crate) mod modal;
mod option_triggers;
mod outlets;
pub(crate) mod parts;
pub mod payment;
mod phyrexian;
mod power_up;
mod replicate;
mod spent;
pub(crate) mod splice;
mod stack;
pub mod start;
mod steps;
mod targeted;
mod targets;
mod timing;
mod x_options;

pub(crate) use adventure::finish_adventure;
pub use convoke::card_pays as pays_with_objects;
pub use cost_choice::cost_alternatives;
pub use costs::{
    activation_mana, cast_payable, chosen_cost_being_paid, cost_being_cast, cost_in_hand,
};
pub use legal::{
    castable_from_graveyard, miracle_payable, payable_responses, phyrexian_least_life, pointless,
};
pub(crate) use legal::{priority_options, refusal};
pub use parts::mana_before_parts;
pub(crate) use replicate::{cast_amount, remember_kicked, times_kicked};
pub use spent::converge_x;
pub(crate) use spent::{
    carry_mana_spent, pays as spent_pays, reads_color_spent, reads_colors_spent,
    remember_mana_spent,
};
pub(crate) use stack::{finish_resolving, leave_stack, unstack};
pub(crate) use start::search_cast_options;
pub(crate) use steps::{begin_activate, begin_cast, decision, perform};
pub(crate) use targeted::{targeted, top_targeted};
pub use targets::target_takes;
pub(crate) use targets::{
    Itself, TargetSet, changed_targets, new_targets, player_matches, spells, still_legal,
    still_legal_for_spec, target_trigger,
};
pub(crate) use timing::sorcery_timing;
