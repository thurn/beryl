//! Keyword abilities that bring a card or a copy of it back from where it went: unearth,
//! eternalize and embalm from a graveyard, and rebound, which exiles a spell cast from the hand
//! as it resolves so that its owner may cast it again at their next upkeep.

use crate::Ability;
use crate::effect::build::may_cast_free;
use crate::effect::{Effect, Objects, Players};
use crate::ids::TurnStep;
use crate::trigger::Trigger;

use super::OfKind;

/// When rebound's delayed ability triggers: "at the beginning of your next upkeep".
pub(crate) static REBOUND_TRIGGER: Trigger = Trigger::step(TurnStep::Upkeep, Players::You).next();

/// What rebound's delayed ability does: "you may cast this card from exile without paying its
/// mana cost". The card is the one the spell became in exile, which the ability carries.
static REBOUND_CAST: Effect = may_cast_free(Players::You, Objects::Carried);

impl Ability {
    /// Rebound ([CR 702.88a]): "Rebound appears on some instants and sorceries. It represents
    /// a static ability that functions while the spell is on the stack and may create a
    /// delayed triggered ability. 'Rebound' means 'If
    /// this spell was cast from your hand, instead of putting it into your graveyard as it
    /// resolves, exile it and, at the beginning of your next upkeep, you may cast this card
    /// from exile without paying its mana cost.'"
    ///
    /// The ability is the delayed triggered ability the replacement creates, carrying the card
    /// it exiled, and the rules exile the spell as it resolves when its face has one. A spell
    /// with two is exiled once, and one delayed ability is created ([CR 702.88c]): "Multiple
    /// instances of rebound on the same spell are redundant." Its trigger is always
    /// [`REBOUND_TRIGGER`], which [`Ability::trigger`] returns. Staggershock, Distortion Strike
    /// and Ephemerate have it.
    ///
    /// [CR 702.88a]: https://yawgatog.com/resources/magic-rules/#R70288a
    /// [CR 702.88c]: https://yawgatog.com/resources/magic-rules/#R70288c
    pub const fn rebound() -> Ability {
        Ability {
            of_kind: OfKind::Rebound,
            ..Ability::triggered(&REBOUND_TRIGGER).effect(&REBOUND_CAST)
        }
    }

    /// Whether this is rebound's delayed ability ([`Ability::rebound`]).
    pub const fn is_rebound(&self) -> bool {
        matches!(self.of_kind, OfKind::Rebound)
    }
}
