//! What a trigger event says about the spell or player it happens to.

use super::TriggerEvent;
use crate::ids::Zone;

impl TriggerEvent {
    /// Whether this trigger listens for a player finishing the cast of a spell.
    pub const fn is_cast(self) -> bool {
        matches!(self, Self::Casts | Self::CastsFrom(_))
    }

    /// Whether the effect may refer to the player named by this event as "that player".
    pub const fn names_a_player(self) -> bool {
        self.is_cast()
            || matches!(
                self,
                Self::Discards
                    | Self::PlaysLand
                    | Self::DealsCombatDamageToPlayer(_)
                    | Self::DealsDamageToPlayer
                    | Self::Takes(_)
                    | Self::CombatDamageBatch
                    | Self::BecomesTargetOfSpellOrAbility
                    | Self::GainsLife
                    | Self::LosesLife
            )
    }

    /// Whether this cast trigger accepts a spell cast from `origin`.
    pub fn matches_cast_from(self, origin: Zone) -> bool {
        matches!(self, Self::Casts) || matches!(self, Self::CastsFrom(zone) if zone == origin)
    }
}
