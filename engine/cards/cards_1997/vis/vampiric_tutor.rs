// Generated from the card store by `just card header`: notes go below the end marker.
//! Vampiric Tutor {B}
//! Instant
//!
//! Search your library for a card, then shuffle and put that card on top. You lose 2 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VampiricTutor
    .abilities(&[Ability::spell().effect(&sequence(&[
        search(you(), Filter::Any, Found::OnTopAfterShuffle),
        lose_life(you(), 2),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Vampiric Tutor puts the chosen card on top and costs life")
                .hand(P0, &[Card::VampiricTutor])
                .battlefield(P0, &[Card::Swamp])
                .library(P0, &[Card::Island, Card::Plains])
                .actions(&[
                    ME.casts(Card::VampiricTutor),
                    Resolve,
                    ME.picks(Card::Island),
                    ME.library_top(&[Card::Island]),
                    ME.life(18),
                ]),
        ];
}
