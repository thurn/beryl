// Generated from the card store by `just card header`: notes go below the end marker.
//! Darksteel Colossus {11}
//! Artifact Creature — Golem, 11/11
//!
//! Trample (This creature can deal excess combat damage to the player or planeswalker it's
//! attacking.)
//! Indestructible (Damage and effects that say "destroy" don't destroy this creature.)
//! If Darksteel Colossus would be put into a graveyard from anywhere, reveal Darksteel Colossus and
//! shuffle it into its owner's library instead.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DarksteelColossus
    .keywords(Keywords::INDESTRUCTIBLE.union(Keywords::TRAMPLE))
    .abilities(&[
        Ability::replacing(&Replacement::this_shuffled_instead(Zone::Graveyard)).everywhere(),
    ])
    .card();
