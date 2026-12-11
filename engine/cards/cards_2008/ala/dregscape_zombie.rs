// Generated from the card store by `just card header`: notes go below the end marker.
//! Dregscape Zombie {1}{B}
//! Creature — Zombie, 2/1
//!
//! Unearth {B} ({B}: Return this card from your graveyard to the battlefield. It gains haste. Exile
//! it at the beginning of the next end step or if it would leave the battlefield. Unearth only as a
//! sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DregscapeZombie
    .abilities(&[Ability::unearth(mana("{B}"), 1), Ability::unearth_exile()])
    .card();
