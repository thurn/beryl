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

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Predict names the card put on top by Vampiric Tutor")
            .interaction(&[Card::Predict])
            .hand(P0, &[Card::VampiricTutor, Card::Predict])
            .battlefield(P0, &[Card::Swamp, Card::Island, Card::Island])
            .library(P0, &[Card::Plains, Card::Mountain, Card::Forest])
            .actions(&[
                ME.casts(Card::VampiricTutor),
                Resolve,
                ME.picks(Card::Plains),
                ME.casts(Card::Predict),
                ME.targets_player(ME),
                Resolve,
                ME.names(Card::Plains),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has_cards(Zone::Hand, 2),
            ]),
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
