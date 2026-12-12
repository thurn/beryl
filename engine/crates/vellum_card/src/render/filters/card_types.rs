//! Whether a filter names card types other than creature, which decides whether a trigger
//! on what it accepts says "dies" or "is put into a graveyard".

use crate::Types;
use crate::filter::Filter;

/// Whether `filter` names card types other than creature, so that what it accepts is not
/// said to die: `Some(true)` for "creature or artifact", `Some(false)` for "creature", and
/// `None` where it names no card type.
pub(in crate::render) fn names_noncreatures(filter: &Filter) -> Option<bool> {
    match filter {
        Filter::Types(types) => Some(!types.minus(Types::CREATURE).is_empty()),
        Filter::All(filters) => filters
            .iter()
            .filter_map(names_noncreatures)
            .reduce(|a, b| a && b),
        Filter::AnyOf(filters) => filters
            .iter()
            .filter_map(names_noncreatures)
            .reduce(|a, b| a || b),
        // Other filters name no card type.
        Filter::Any
        | Filter::Supertypes(_)
        | Filter::Keywords(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Tapped
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Token
        | Filter::Commander
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::PowerAtMost(_)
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
        | Filter::ManaCostIs(_)
        | Filter::Not(_)
        | Filter::InZone(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::ToughnessAtMost(_)
        | Filter::EnteredThisTurn
        | Filter::PowerAtLeast(_) => None,
    }
}
