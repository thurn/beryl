// Generated from the card store by `just card header`: notes go below the end marker.
//! Bogslither's Embrace {1}{B}
//! Sorcery
//!
//! As an additional cost to cast this spell, blight 1 or pay {3}. (To blight 1, put a -1/-1 counter
//! on a creature you control.)
//! Exile target creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BogslithersEmbrace
    .additional_cost(&[CostPart::OneOf(&[
        Cost::blight(1),
        Cost::mana(ManaCost::generic(3)),
    ])])
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&exile(target()))])
    .card();
