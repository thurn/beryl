// Generated from the card store by `just card header`: notes go below the end marker.
//! Secrets of the Golden City {1}{U}{U}
//! Sorcery
//!
//! Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the
//! game.)
//! Draw two cards. If you have the city's blessing, draw three cards instead.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SecretsOfTheGoldenCity
    .keywords(Keywords::ASCEND)
    .abilities(&[Ability::spell().effect(&if_else(
        Condition::Holds(you(), vellum_card::PlayerDesignation::CitysBlessing),
        &draw(you(), 3),
        &draw(you(), 2),
    ))])
    .card();
