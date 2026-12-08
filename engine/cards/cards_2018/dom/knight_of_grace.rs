// Generated from the card store by `just card header`: notes go below the end marker.
//! Knight of Grace {1}{W}
//! Creature — Human Knight, 2/2
//!
//! First strike (This creature deals combat damage before creatures without first strike.)
//! Hexproof from black (This creature can't be the target of black spells or abilities your
//! opponents control.)
//! This creature gets +1/+0 as long as any player controls a black permanent.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KnightOfGrace
    .keywords(Keywords::FIRST_STRIKE.union(Keywords::HEXPROOF_FROM_BLACK))
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: Objects::This,
        condition: Some(exists(&permanents(Filter::Colors(Colors::BLACK)))),
        modifications: &[Modification::ModifyPt(1, 0)],
    })])
    .card();
