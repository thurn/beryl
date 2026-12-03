// Generated from the card store by `just card header`: notes go below the end marker.
//! Pact of Negation {0}
//! Instant
//!
//! Counter target spell.
//! At the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PactOfNegation
    .abilities(&[Ability::spell()
        .target(&TargetSpec::spell())
        .effect(&sequence(&[counter(target()), delay(1)])),
        Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You).next()).effect(
            &unless_pays(&lose_game(you()), you(), mana("{3}{U}{U}")),
        )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
