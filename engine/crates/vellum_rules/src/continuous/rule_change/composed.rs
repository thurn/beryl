//! Whether a rule change's filter made of other filters accepts a spell's face.
//!
//! Implements: none. Reads a spell's printed characteristics for a rule change's filter.

use crate::card::{Face, Words};
use crate::filter::Filter;

/// [`super::accepts`], for a filter made of others: out of line, as it calls itself.
pub(super) fn accepts_composed(filter: Filter, face: &Face, x: u64) -> bool {
    match filter {
        Filter::Any => true,
        Filter::Types(types) => face.types.intersects(types),
        Filter::Supertypes(supertypes) => face.supertypes.intersects(supertypes),
        // A rule in force is known by its card, not by the permanent whose text says it, and
        // the spell is not yet an object, so both read as printed.
        Filter::SubtypeWord(word) => face
            .subtypes
            .read(&Words::NONE)
            .contains(word.read(&Words::NONE)),
        Filter::ColorWords(colors) => face.defined_colors().intersects(colors.read(&Words::NONE)),
        Filter::Colorless => face.defined_colors().is_empty(),
        Filter::Colored => !face.defined_colors().is_empty(),
        Filter::Not(filter) => !accepts_composed(*filter, face, x),
        Filter::All(filters) => filters
            .iter()
            .all(|&filter| accepts_composed(filter, face, x)),
        Filter::AnyOf(filters) => filters
            .iter()
            .any(|&filter| accepts_composed(filter, face, x)),
        // See CR 202.3e: "X is treated as the number chosen for it while the object is on
        // the stack." A caller evaluating a card outside the stack passes zero.
        Filter::ManaValueAtMost(n) => face.cost.total(x) <= u64::from(n),
        Filter::ManaCostIs(costs) => face.has_mana_cost && costs.contains(&face.cost),
        Filter::Named(name) => face.name == name,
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
        | Filter::InZone(_) => {
            unreachable!("the card table refuses a filter that is not of a spell's own")
        }
    }
}
