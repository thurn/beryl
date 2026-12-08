// Generated from the card store by `just card header`: notes go below the end marker.
//! Darksteel Citadel
//! Artifact Land
//!
//! Indestructible
//! {T}: Add {C}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DarksteelCitadel
    .keywords(Keywords::INDESTRUCTIBLE)
    .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))])
    .card();
