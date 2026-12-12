// Generated from the card store by `just card header`: notes go below the end marker.
//! Pain Seer {1}{B}
//! Creature — Human Wizard, 2/2
//!
//! Inspired — Whenever this creature becomes untapped, reveal the top card of your library and put
//! that card into your hand. You lose life equal to that card's mana value.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PainSeer
    .abilities(&[Ability::triggered(&Trigger::BECOMES_UNTAPPED)
        .inspired()
        .effect(&sequence(&[
            reveal(top_of_library(&you(), 1)),
            return_to_hand(those()),
            Effect::LoseLife {
                player: you(),
                amount: Amount::ManaValue(those()),
            },
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SEER: &str = Card::PainSeer;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Pain Seer untapping reveals the top card, takes it and loses its mana value",
        )
        .interaction(&[Card::LightningBolt])
        .at(2, P1, TurnStep::End)
        .permanents(P0, &[Permanent::new(SEER).tapped()])
        .library(P0, &[Card::LightningBolt, Card::Plains, Card::Plains])
        .actions(&[
            advance_to(3, TurnStep::Upkeep),
            Resolve,
            ME.has(Zone::Hand, Card::LightningBolt, 1),
            ME.life(19),
            THEM.life(20),
        ]),
        Scenario::new("Pain Seer does not trigger when another creature untaps")
            .at(2, P1, TurnStep::End)
            .battlefield(P0, &[SEER])
            .permanents(P0, &[Permanent::new(Prop::Vanilla).tapped()])
            .library(P0, &[Card::Plains, Card::Plains, Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::PrecombatMain),
                ME.tapped(Prop::Vanilla, 0),
                stack(0),
                ME.has_cards(Zone::Library, 2),
                ME.life(20),
            ]),
    ];
}
