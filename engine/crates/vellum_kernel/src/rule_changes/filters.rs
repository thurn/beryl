//! The filters a rule change may read, by what reads them.
//!
//! Implements: none. Classifies the filters of rule changes described by card definitions.

use vellum_card::Filter;

/// Whether a filter of the permanents whose abilities can't be activated reads only what a
/// permanent is and the controller of the permanent that makes the change: no chosen name, no X
/// and no other object.
pub(super) fn of_a_permanent(filter: Filter) -> bool {
    match filter {
        Filter::HasChosenName
        | Filter::SameNameAs(_)
        | Filter::ManaValueAtMostX
        | Filter::ManaValueAtMostPower
        | Filter::PowerLessThanThis
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_) => false,
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::Renowned
        | Filter::Unpaired
        | Filter::RingBearer(_)
        | Filter::FaceDown
        | Filter::Saddled
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Commander
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::Keywords(_)
        | Filter::ManaValueIs(_)
        | Filter::InZone(_) => true,
        Filter::Not(filter) => of_a_permanent(*filter),
        Filter::All(filters) | Filter::AnyOf(filters) => {
            filters.iter().all(|&filter| of_a_permanent(filter))
        }
    }
}

/// Whether a block filter needs the controller (see CR 109.5) or rules text (see CR 612.1)
/// of the object that makes it. A rule on another object keeps only its number.
pub(super) fn reads_block_rule_source(filter: Filter) -> bool {
    match filter {
        Filter::SubtypeWord(_) | Filter::ColorWords(_) | Filter::Whose(_) | Filter::Owned(_) => {
            true
        }
        Filter::Not(filter) => reads_block_rule_source(*filter),
        Filter::All(filters) | Filter::AnyOf(filters) => {
            filters.iter().copied().any(reads_block_rule_source)
        }
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::Keywords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::PowerAtLeast(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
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
    }
}
