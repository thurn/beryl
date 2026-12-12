// Generated from the card store by `just card header`: notes go below the end marker.
//! Ransom Note {1}
//! Artifact — Clue
//!
//! When this artifact enters, surveil 1.
//! {2}, Sacrifice this artifact: Choose one —
//! • Cloak the top card of your library.
//! • Goad target creature.
//! • Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::RansomNote
    .abilities(&[
        when_enters(&surveil(you(), 1)),
        Ability::activated_modal(
            Cost::of(ManaCost::generic(2), &[CostPart::SACRIFICE]),
            &Modal {
                tiered: false,
                choose: 1,
                repeat: false,
                extra: None,
                modes: &[
                    Mode::new(&Effect::cloak_top(&Players::You, 1), &[]),
                    Mode::new(&goad(target()), &[TargetSpec::creature()]),
                    Mode::new(&draw(you(), 1), &[]),
                ],
                spree: false,
            },
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
