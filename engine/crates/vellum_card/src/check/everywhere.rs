//! What the check admits of a continuous effect on objects in every zone
//! ([`crate::Objects::Everywhere`]): the changes it may make and the condition it may have.

use crate::continuous::{LayerSpec, Modification};
use crate::effect::{Condition, Players};

/// Whether every one of `modifications` changes only card types, subtypes or colors (layers
/// 4 and 5), or grants escape, which works only from a graveyard: the changes an effect on
/// objects in every zone may make ([`Malformed::Everywhere`]).
const fn reaches_every_zone(modifications: &[Modification]) -> bool {
    let mut i = 0;
    while i < modifications.len() {
        if !matches!(
            modifications[i],
            Modification::AddTypes(_)
                | Modification::RemoveTypes(_)
                | Modification::SetTypes(_)
                | Modification::AddSubtypeWord(_)
                | Modification::SetSubtypeWord(_)
                | Modification::SetColorWords(_)
                | Modification::AddColorWords(_)
                | Modification::AddChosenColor
                | Modification::GrantEscape
                | Modification::GrantRetrace
                | Modification::AddEveryCreatureType
        ) {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether every one of `modifications` grants a way to cast a card from a graveyard: escape
/// or retrace, which the casting rules read of the card as it could be cast, so a condition on
/// them is read then too.
const fn grants_graveyard_casts(modifications: &[Modification]) -> bool {
    let mut i = 0;
    while i < modifications.len() {
        if !matches!(
            modifications[i],
            Modification::GrantEscape | Modification::GrantRetrace
        ) {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether `condition` asks only whose turn it is, of the source's controller or of their
/// opponents, as Six's "During your turn" does: the condition an effect on objects in every
/// zone may have, read as a card is cast.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other condition is refused"
)]
const fn asks_turn(condition: &Condition) -> bool {
    match condition {
        Condition::TurnOf(Players::You | Players::EachOpponent) => true,
        Condition::Not(inner) => asks_turn(inner),
        _ => false,
    }
}

/// Whether the check admits `layer`, an effect on objects in every zone: its changes are ones
/// such an effect may make, and its condition, if any, asks only whose turn it is of an effect
/// that grants a way to cast from a graveyard.
pub(super) const fn admits_everywhere(layer: &LayerSpec) -> bool {
    reaches_every_zone(layer.modifications)
        && match &layer.condition {
            None => true,
            Some(condition) => grants_graveyard_casts(layer.modifications) && asks_turn(condition),
        }
}
