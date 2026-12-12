//! Classification of spell timing and cost rules.
//!
//! Implements: none. Validates the spell filters used by rule changes.

use vellum_card::{AbilityCost, AbilitySources, Amount, Filter, Governed, When};

use super::{RuleKind, Unchecked};

/// [`RuleKind::of`] for a change to what casting the spells `spells` accepts costs: a change
/// to the total cost, or an alternative cost. An alternative cost other than none would be
/// priced where the mana cost is, and no code does that yet.
pub(super) fn of_cost(what: Governed, spells: Filter) -> Result<RuleKind, Unchecked> {
    if matches!(what, Governed::SpellCosts { .. }) && spells == Filter::HasChosenName {
        return Ok(RuleKind::SpellCost);
    }
    if !of_a_spells_characteristics(spells) {
        return Err(Unchecked::Filter);
    }
    if let Governed::AlternativeCost { cost, .. } = what {
        if cost == vellum_card::ManaCost::NONE {
            Ok(RuleKind::AlternativeCost)
        } else {
            Err(Unchecked::Rule)
        }
    } else {
        Ok(RuleKind::SpellCost)
    }
}

/// [`RuleKind::of`] for a change to when the spells `filter` accepts may be cast, for players
/// a check can read if `supported_players`.
pub(super) fn of_casting(
    filter: Filter,
    when: When,
    supported_players: bool,
) -> Result<RuleKind, Unchecked> {
    let supported_filter = if when == When::Never && filter.has_cast_mana_value_limit() {
        of_cast_prohibition(filter)
    } else {
        of_a_spells_characteristics(filter)
    };
    if !supported_filter {
        return Err(Unchecked::Filter);
    }
    if !supported_players {
        return Err(Unchecked::Players);
    }
    Ok(match when {
        When::OnlyAsSorcery => RuleKind::CastOnlyAsSorcery,
        When::AsInstant => RuleKind::CastAsInstant,
        When::Never => RuleKind::CantCast,
        When::AsUsual => return Err(Unchecked::Rule),
    })
}

/// An upper limit must stay violated as X grows. A negated upper limit or a second
/// mana-value comparison can require a different search for legal X choices.
fn of_cast_prohibition(filter: Filter) -> bool {
    if let Filter::ManaValueGreaterThan(amount) = filter {
        matches!(amount, Amount::Fixed(_)) || amount.counts_casters_lands()
    } else if let Filter::All(filters) | Filter::AnyOf(filters) = filter {
        filters.iter().copied().all(of_cast_prohibition)
    } else {
        of_spell_characteristics(filter, false)
    }
}

/// Whether a filter asks only for what a spell is by its own characteristics, which is all
/// that is read of a spell a player has yet to cast.
pub(super) fn of_a_spells_characteristics(filter: Filter) -> bool {
    of_spell_characteristics(filter, true)
}

fn of_spell_characteristics(filter: Filter, allow_mana_value_at_most: bool) -> bool {
    match filter {
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Named(_)
        | Filter::ManaCostIs(_) => true,
        Filter::ManaValueAtMost(_) => allow_mana_value_at_most,
        Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Commander
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::InZone(_) => false,
        Filter::Not(filter) => of_spell_characteristics(*filter, allow_mana_value_at_most),
        Filter::All(filters) | Filter::AnyOf(filters) => filters
            .iter()
            .all(|&filter| of_spell_characteristics(filter, allow_mana_value_at_most)),
    }
}

/// [`RuleKind::of`] for a change to what activating the activated abilities of some sources
/// costs, which changes the cost as the rules already have the abilities activated: of the
/// permanents a filter accepts, read for the controller of the permanent with the ability, of
/// the permanent an Aura or Equipment is attached to, or of every source.
pub(super) fn of_ability_cost(cost: AbilityCost, when: When) -> Result<RuleKind, Unchecked> {
    match (cost.sources, when) {
        (_, When::Never | When::OnlyAsSorcery | When::AsInstant)
        | (AbilitySources::Named(_), _) => Err(Unchecked::Rule),
        (AbilitySources::Matching(filter), _) if !super::of_a_permanent(filter) => {
            Err(Unchecked::Filter)
        }
        (AbilitySources::Matching(_) | AbilitySources::AttachedTo | AbilitySources::Any, _) => {
            Ok(RuleKind::AbilityCost)
        }
    }
}
