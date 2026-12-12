// Generated from the card store by `just card header`: notes go below the end marker.
//! Wolfir Silverheart {3}{G}{G}
//! Creature — Wolf Warrior, 4/4
//!
//! Soulbond (You may pair this creature with another unpaired creature when either enters. They
//! remain paired for as long as you control both of them.)
//! As long as this creature is paired with another creature, each of those creatures gets +4/+4.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WolfirSilverheart
    .abilities(&[
        Ability::soulbond(),
        Ability::soulbond_other(),
        Ability::static_ability(&LayerSpec {
            affected: Objects::Pair,
            condition: Some(Condition::Paired(Objects::This)),
            modifications: &[Modification::ModifyPt(4, 4)],
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
