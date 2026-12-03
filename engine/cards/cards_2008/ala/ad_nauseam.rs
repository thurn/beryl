// Generated from the card store by `just card header`: notes go below the end marker.
//! Ad Nauseam {3}{B}{B}
//! Instant
//!
//! Reveal the top card of your library and put that card into your hand. You lose life equal to its
//! mana value. You may repeat this process any number of times.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AdNauseam
    .abilities(&[Ability::spell().effect(&may_repeat(
        you(),
        &sequence(&[
            reveal(top_of_library(&you(), 1)),
            return_to_hand(those()),
            Effect::LoseLife {
                player: you(),
                amount: Amount::ManaValue(those()),
            },
        ]),
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
