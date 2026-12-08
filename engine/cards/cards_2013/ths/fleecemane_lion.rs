// Generated from the card store by `just card header`: notes go below the end marker.
//! Fleecemane Lion {G}{W}
//! Creature — Cat, 3/3
//!
//! {3}{G}{W}: Monstrosity 1. (If this creature isn't monstrous, put a +1/+1 counter on it and it
//! becomes monstrous.)
//! As long as this creature is monstrous, it has hexproof and indestructible.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FleecemaneLion
    .abilities(&[
        Ability::activated(Cost::mana(mana("{3}{G}{W}"))).effect(&monstrosity(1)),
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::Monstrous(Objects::This)),
            modifications: &[Modification::AddKeywords(
                Keywords::HEXPROOF.union(Keywords::INDESTRUCTIBLE),
            )],
        }),
    ])
    .card();
