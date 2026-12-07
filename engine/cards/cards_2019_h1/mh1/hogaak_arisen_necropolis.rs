// Generated from the card store by `just card header`: notes go below the end marker.
//! Hogaak, Arisen Necropolis {5}{B/G}{B/G}
//! Legendary Creature — Avatar, 8/8
//!
//! You can't spend mana to cast this spell.
//! Convoke, delve (Each creature you tap while casting this spell pays for {1} or one mana of that
//! creature's color. Each card you exile from your graveyard pays for {1}.)
//! You may cast this card from your graveyard.
//! Trample
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::HogaakArisenNecropolis
    .keywords(
        Keywords::CONVOKE
            .union(Keywords::DELVE)
            .union(Keywords::TRAMPLE),
    )
    .abilities(&[
        Ability::cant_spend_mana(),
        Ability::cast_self_from(Zone::Graveyard),
    ])
    .card();
