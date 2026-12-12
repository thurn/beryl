// Generated from the card store by `just card header`: notes go below the end marker.
//! Fire Sages {1}{R}
//! Creature — Human Cleric, 2/2
//!
//! Firebending 1 (Whenever this creature attacks, add {R}. This mana lasts until end of combat.)
//! {1}{R}{R}: Put a +1/+1 counter on this creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FireSages
    .abilities(&[
        firebending(1),
        Ability::activated(Cost::mana(mana("{1}{R}{R}"))).effect(&add_counters(
            this(),
            CounterKind::PlusOne,
            1,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
