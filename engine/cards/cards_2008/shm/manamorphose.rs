// Generated from the card store by `just card header`: notes go below the end marker.
//! Manamorphose {1}{R/G}
//! Instant
//!
//! Add two mana in any combination of colors.
//! Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Manamorphose
    .abilities(&[Ability::spell().effect(&sequence(&[
        add_mana_in_any_combination(you(), Amount::Fixed(2)),
        draw(you(), 1),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Manamorphose costs three under Trinisphere")
            .interaction(&[Card::Trinisphere])
            .battlefield(
                P0,
                &[Card::Trinisphere, Card::Forest, Card::Forest, Card::Forest],
            )
            .hand(P0, &[Card::Manamorphose])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.casts(Card::Manamorphose),
                ME.tapped(Card::Forest, 3),
                Resolve,
                ME.chooses_color(Colors::WHITE),
                ME.chooses_color(Colors::BLUE),
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
        Scenario::new("Manamorphose chooses two mana colors before drawing")
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[Card::Manamorphose])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.casts(Card::Manamorphose),
                Resolve,
                ME.chooses_color(Colors::WHITE),
                ME.has_cards(Zone::Hand, 0),
                ME.chooses_color(Colors::BLUE),
                ME.mana(ManaColor::White, 1),
                ME.mana(ManaColor::Blue, 1),
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
    ];
}
