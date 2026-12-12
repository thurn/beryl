//! The characteristics a static ability's continuous effect reads of the layer results:
//! to find whether it exists and what it applies to, and to get the amounts it changes by.
//!
//! Implements: none. Read sets for the dependency and simultaneous-entry checks.

use vellum_kernel::static_ability::{self, GraveyardScope};

use vellum_card::Amount;

use super::filter_reads;
use crate::card::Objects;
use crate::layout::Layout;
use crate::state::{Characteristics, LayerChange};

/// The characteristics finding whether a static ability with the continuous effect `spec`
/// exists, and what it applies to, read of the layer results: whether its permanent has lost
/// it, which only a removal of abilities changes; what its filter reads, for a set "each
/// other" or not; and, for an "as long as" that reads the results, what filters read. The
/// test of what may depend on what ([`super::dependency`]) and of whether the order of
/// permanents entering together matters ([`super::together`]) both ask it, so the two never
/// disagree.
pub(in crate::continuous::layers) fn existence_reads(
    spec: &vellum_card::LayerSpec,
) -> Characteristics {
    let mut reads = Characteristics::REMOVES_ABILITIES;
    if let Objects::All { filter, .. }
    | Objects::Everywhere(filter)
    | Objects::Other(&Objects::All { filter, .. }) = spec.affected
    {
        reads = reads.union(filter_reads(filter));
    }
    if let Some(condition) = spec.condition.as_ref()
        && static_ability::reads_results(condition)
    {
        // A devotion reads who controls each permanent, and their mana costs, which only copy
        // effects change, and those apply before every layer.
        reads = reads.union(if static_ability::reads_only_controller(condition) {
            Characteristics::CONTROLLER
        } else {
            Characteristics::FILTERED
        });
    }
    reads
}

/// The characteristics a static ability's change reads to get its amounts as the layer applies,
/// or the player it names.
pub(in crate::continuous::layers) fn amount_reads<L: Layout>(
    spec: &vellum_card::LayerSpec,
    change: LayerChange<L>,
) -> Characteristics {
    fn of(amount: &Amount) -> Characteristics {
        match *amount {
            Amount::CardTypesAmong(objects) => match GraveyardScope::of(objects) {
                Some(GraveyardScope::Controller) => Characteristics::CONTROLLER,
                Some(GraveyardScope::All) | None => Characteristics::NONE,
            },
            // The counters on the permanent with the ability, which no layer changes.
            // The X an X/X token remembers, which no layer changes.
            Amount::Fixed(_)
            | Amount::X
            | Amount::ManaValue(Objects::Those)
            | Amount::Counters(Objects::This, _) => Characteristics::NONE,
            Amount::Times(_, amount)
            | Amount::Plus(_, amount)
            | Amount::DividedBy { of: amount, .. }
            | Amount::Half { of: amount, .. } => of(amount),
            Amount::Count(&Objects::All { filter, .. }) => filter_reads(filter),
            Amount::Count(objects)
                if matches!(
                    GraveyardScope::of(objects),
                    Some(GraveyardScope::Controller)
                ) =>
            {
                Characteristics::CONTROLLER
            }
            Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::Devoured(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::PlayerCounters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::Fewest(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)
            | Amount::Party(_) => Characteristics::FILTERED,
            // Powers are layer 7's results.
            Amount::DifferentPowers(_) => Characteristics::FILTERED.union(Characteristics::PT),
        }
    }
    let part = match change {
        LayerChange::Read { part, .. } => part,
        // A static "you control" reads its own permanent's controller ([`settle`]).
        LayerChange::Control(_) => return Characteristics::CONTROLLER,
        LayerChange::AddTypes(_)
        | LayerChange::AddSupertypes(_)
        | LayerChange::RemoveTypes(_)
        | LayerChange::SetTypes(_)
        | LayerChange::AddSubtype(_)
        | LayerChange::SetLandTypes(_)
        | LayerChange::AddKeywords(_)
        | LayerChange::Grant(..)
        | LayerChange::SetColors(_)
        | LayerChange::AddColors(_)
        | LayerChange::LoseAllAbilities
        | LayerChange::LoseAbility(_)
        | LayerChange::DefinedPower(_)
        | LayerChange::SetBasePt(..)
        | LayerChange::ModifyPt(..)
        | LayerChange::SwitchPt
        | LayerChange::SetSubtype(_)
        | LayerChange::DefinedPt(..)
        | LayerChange::AddProtection(_)
        | LayerChange::GrantEscape
        | LayerChange::GrantRetrace
        | LayerChange::AddEveryCreatureType
        | LayerChange::Lend { .. } => return Characteristics::NONE,
    };
    match static_ability::amounts_of(spec, part) {
        (power, None) => of(power),
        (power, Some(toughness)) => of(power).union(of(toughness)),
    }
}
