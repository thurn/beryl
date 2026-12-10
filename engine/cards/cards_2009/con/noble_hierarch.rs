// Generated from the card store by `just card header`: notes go below the end marker.
//! Noble Hierarch {G}
//! Creature — Human Druid, 0/1
//!
//! Exalted (Whenever a creature you control attacks alone, that creature gets +1/+1 until end of
//! turn.)
//! {T}: Add {G}, {W}, or {U}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::NobleHierarch
    .abilities(&[
        Ability::exalted(),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
