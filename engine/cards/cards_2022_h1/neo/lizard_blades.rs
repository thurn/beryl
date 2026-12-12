// Generated from the card store by `just card header`: notes go below the end marker.
//! Lizard Blades {1}{R}
//! Artifact Creature — Equipment Lizard, 1/1
//!
//! Double strike
//! Equipped creature has double strike.
//! Reconfigure {2} ({2}: Attach to target creature you control; or unattach from a creature.
//! Reconfigure only as a sorcery. While attached, this isn't a creature.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::LizardBlades
    .keywords(Keywords::DOUBLE_STRIKE)
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::AddKeywords(Keywords::DOUBLE_STRIKE)],
        }),
        Ability::reconfigure_attach(mana("{2}")),
        Ability::reconfigure_unattach(mana("{2}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
