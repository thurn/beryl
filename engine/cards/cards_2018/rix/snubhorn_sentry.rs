// Generated from the card store by `just card header`: notes go below the end marker.
//! Snubhorn Sentry {W}
//! Creature — Dinosaur, 0/3
//!
//! Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the
//! game.)
//! This creature gets +3/+0 as long as you have the city's blessing.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SnubhornSentry
    .keywords(Keywords::ASCEND)
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: Objects::This,
        condition: Some(Condition::Holds(
            you(),
            vellum_card::PlayerDesignation::CitysBlessing,
        )),
        modifications: &[Modification::ModifyPt(3, 0)],
    })])
    .card();
