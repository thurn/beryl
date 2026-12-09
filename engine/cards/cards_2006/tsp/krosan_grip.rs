// Generated from the card store by `just card header`: notes go below the end marker.
//! Krosan Grip {2}{G}
//! Instant
//!
//! Split second (As long as this spell is on the stack, players can't cast spells or activate
//! abilities that aren't mana abilities.)
//! Destroy target artifact or enchantment.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KrosanGrip
    .abilities(&[
        Ability::split_second(),
        Ability::spell()
            .target(&TargetSpec::permanent(Filter::Types(
                Types::ARTIFACT.union(Types::ENCHANTMENT),
            )))
            .effect(&destroy(target())),
    ])
    .card();
