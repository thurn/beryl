// Generated from the card store by `just card header`: notes go below the end marker.
//! Silkweaver Elite {2}{G}
//! Creature — Elf Archer, 2/2
//!
//! Reach (This creature can block creatures with flying.)
//! Revolt — When this creature enters, if a permanent left the battlefield under your control this
//! turn, draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SilkweaverElite
    .keywords(Keywords::REACH)
    .abilities(&[Ability::triggered(&Trigger::ENTERS)
        .only_if(&Condition::PermanentLeftBattlefield(Players::You))
        .effect(&draw(you(), 1))
        .revolt()])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
