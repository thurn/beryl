// Generated from the card store by `just card header`: notes go below the end marker.
//! Consider {U}
//! Instant
//!
//! Surveil 1. (Look at the top card of your library. You may put it into your graveyard.)
//! Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Consider
    .abilities(&[Ability::spell().effect(&sequence(&[surveil(you(), 1), draw(you(), 1)]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const fn consider(name: &'static str) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[Card::Consider])
            .library(P0, &[Card::Plains, Card::Swamp])
    }

    pub const SCENARIOS: &[Scenario] = &[
        consider("Consider draws the next card after putting the top card into the graveyard")
            .actions(&[
                ME.casts(Card::Consider),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has(Zone::Hand, Card::Swamp, 1),
            ]),
        consider("Consider draws the card kept on top").actions(&[
            ME.casts(Card::Consider),
            Resolve,
            ME.done_picking(),
            ME.has(Zone::Hand, Card::Plains, 1),
            ME.library_top(&[Card::Swamp]),
        ]),
    ];
}
