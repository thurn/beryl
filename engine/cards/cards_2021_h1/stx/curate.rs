// Generated from the card store by `just card header`: notes go below the end marker.
//! Curate {1}{U}
//! Instant
//!
//! Surveil 2. (Look at the top two cards of your library, then put any number of them into your
//! graveyard and the rest on top of your library in any order.)
//! Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Curate
    .abilities(&[Ability::spell().effect(&sequence(&[surveil(you(), 2), draw(you(), 1)]))])
    .card();
