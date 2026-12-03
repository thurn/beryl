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

    /// Three reveals and a stop: each card is put into the hand after it is seen, its mana value
    /// (2, 1, then 3) is lost as life, and the player decides after each card.
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Ad Nauseam: three reveals, then the player stops")
            .battlefield(P0, &[Card::Swamp; 5])
            .hand(P0, &[Card::AdNauseam])
            .library(
                P0,
                &[
                    Prop::GreenCreature,
                    Prop::Artifact,
                    Prop::FlashCreature,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(Card::AdNauseam),
                Resolve,
                ME.yes(),
                ME.yes(),
                ME.no(),
                ME.life(14),
                ME.has_cards(Zone::Hand, 3),
                ME.has(Zone::Hand, Prop::FlashCreature, 1),
                ME.has_cards(Zone::Library, 1),
            ]),
        // Force of Will has mana value 5, and the player is at 4 life: the life total goes
        // to -1 and the spell is still not finished, so the player may reveal another card.
        // The state-based action ends the game only once the spell has finished.
        Scenario::new("Ad Nauseam may go on at a life total below zero and loses afterwards")
            .interaction(&[Card::ForceOfWill])
            .battlefield(P0, &[Card::Swamp; 5])
            .hand(P0, &[Card::AdNauseam])
            .life(P0, 4)
            .library(P0, &[Card::ForceOfWill, Card::Island, Card::Island])
            .actions(&[
                ME.casts(Card::AdNauseam),
                Resolve,
                ME.has(Zone::Hand, Card::ForceOfWill, 1),
                ME.yes(),
                ME.has_cards(Zone::Hand, 2),
                ME.no(),
                ME.life(-1),
                wins(THEM),
            ]),
    ];
}
