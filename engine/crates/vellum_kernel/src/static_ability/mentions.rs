//! Which filters ask about a permanent's tapped status or its counters, for the layer inputs a
//! static ability reads ([`super::Inputs`]).
//!
//! Implements: none. Classifies filters for the layers' inputs.

use vellum_card::Filter;

/// Whether `filter` asks if a permanent is tapped.
pub(super) fn mentions_tapped(filter: Filter) -> bool {
    match filter {
        Filter::Tapped => true,
        Filter::Not(filter) => mentions_tapped(*filter),
        Filter::All(filters) | Filter::AnyOf(filters) => {
            filters.iter().any(|&filter| mentions_tapped(filter))
        }
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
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
    }
}

/// Whether `filter` asks if a permanent has a counter of some kind.
pub(super) fn mentions_counter(filter: Filter) -> bool {
    match filter {
        Filter::WithCounter(_) => true,
        Filter::Not(filter) => mentions_counter(*filter),
        Filter::All(filters) | Filter::AnyOf(filters) => {
            filters.iter().any(|&filter| mentions_counter(filter))
        }
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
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
    }
}
