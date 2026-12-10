// Generated from the card store by `just card header`: notes go below the end marker.
//! Fallowsage {3}{U}
//! Creature — Merfolk Wizard, 2/2
//!
//! Whenever this creature becomes tapped, you may draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Fallowsage
    .abilities(&[Ability::triggered(&Trigger::BECOMES_TAPPED).effect(&may(you(), &draw(you(), 1)))])
    .card();
