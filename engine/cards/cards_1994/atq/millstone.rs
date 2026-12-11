// Generated from the card store by `just card header`: notes go below the end marker.
//! Millstone {2}
//! Artifact
//!
//! {2}, {T}: Target player mills two cards.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Millstone
    .abilities(
        &[Ability::activated(Cost::of(mana("{2}"), &[CostPart::TAP]))
            .target(&TargetSpec::player())
            .effect(&mill(target_player(), 2))],
    )
    .card();
