// Generated from the card store by `just card header`: notes go below the end marker.
//! Command Tower
//! Land
//!
//! {T}: Add one mana of any color in your commander's color identity.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CommandTower
    .abilities(&[Ability::mana_of(
        Cost::TAP,
        &[Term::commander_identity(1)],
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TOWER: &str = Card::CommandTower;

    pub const SCENARIOS: &[Scenario] = &[
        // A player in a constructed game has no commander, so their commander's color identity
        // is undefined and the ability adds no mana (CR 903.4f).
        Scenario::new("Command Tower makes no mana without a commander")
            .battlefield(P0, &[TOWER])
            .actions(&[
                ME.activates(TOWER, 0),
                Action::assert(Assertion::ManaPool {
                    player: P0,
                    amounts: [0; 6],
                }),
                ME.tapped(TOWER, 1),
            ]),
    ];
}
