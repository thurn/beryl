// Generated from the card store by `just card header`: notes go below the end marker.
//! Jayemdae Tome {4}
//! Artifact — Book
//!
//! {4}, {T}: Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::JayemdaeTome
    .abilities(&[
        Ability::activated(Cost::of(mana("{4}"), &[CostPart::TAP])).effect(&draw(you(), 1))
    ])
    .card();
