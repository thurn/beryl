// Generated from the card store by `just card header`: notes go below the end marker.
//! Crystal Rod {1}
//! Artifact
//!
//! Whenever a player casts a blue spell, you may pay {1}. If you do, you gain 1 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CrystalRod
    .abilities(&[Ability::triggered(&Trigger::casts(
        Players::EachPlayer,
        Filter::Colors(Colors::BLUE),
    ))
    .effect(&sequence(&[
        may_pay(you(), mana("{1}")),
        if_then(if_you_do(), &gain_life(you(), 1)),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
