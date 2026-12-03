// Generated from the card store by `just card header`: notes go below the end marker.
//! Pact of Negation {0}
//! Instant
//!
//! Counter target spell.
//! At the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PactOfNegation
    .abilities(&[
        Ability::spell()
            .target(&TargetSpec::spell())
            .effect(&sequence(&[counter(target()), delay(1)])),
        Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You).next())
            .effect(&unless_pays(&lose_game(you()), you(), mana("{3}{U}{U}"))),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    /// P1 pacts P0's spell on P0's turn 1, so P1's next upkeep is turn 2.
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Pact of Negation: the upkeep payment is made")
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Artifact])
            .hand(P1, &[Card::PactOfNegation])
            .battlefield(P1, &[Card::Island; 5])
            .actions(&[
                ME.casts(Prop::Artifact),
                THEM.casts(Card::PactOfNegation),
                THEM.has(Zone::Graveyard, Card::PactOfNegation, 1),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                THEM.yes(),
                THEM.mana(ManaColor::Blue, 0),
                advance_to(2, TurnStep::Draw),
                THEM.life(20),
            ]),
        Scenario::new("Pact of Negation: the upkeep payment is declined and the game is lost")
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Artifact])
            .hand(P1, &[Card::PactOfNegation])
            .battlefield(P1, &[Card::Island; 5])
            .actions(&[
                ME.casts(Prop::Artifact),
                THEM.casts(Card::PactOfNegation),
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                THEM.no(),
                wins(ME),
            ]),
        Scenario::new("Pact of Negation cast in its controller's own upkeep waits a turn")
            .battlefield(
                P1,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P1, &[Prop::FlashCreature, Card::PactOfNegation])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                THEM.casts(Prop::FlashCreature),
                THEM.casts(Card::PactOfNegation),
                advance_to(3, TurnStep::Draw),
                THEM.life(20),
                advance_to(4, TurnStep::Upkeep),
                THEM.passes(),
                THEM.yes(),
                THEM.life(20),
            ]),
    ];
}
