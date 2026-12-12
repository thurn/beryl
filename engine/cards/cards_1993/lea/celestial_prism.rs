// Generated from the card store by `just card header`: notes go below the end marker.
//! Celestial Prism {3}
//! Artifact
//!
//! {2}, {T}: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CelestialPrism
    .abilities(&[Ability::mana(
        Cost::of(mana("{2}"), &[CostPart::TAP]),
        ManaSet::any_color(1),
    )])
    .card();

