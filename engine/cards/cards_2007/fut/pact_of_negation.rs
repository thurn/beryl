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
        // Force of Will counters Pact of Negation, so the Pact doesn't resolve and never sets up
        // its delayed trigger: nothing happens at P1's next upkeep. The artifact it targeted
        // then resolves.
        Scenario::new("Pact of Negation countered by Force of Will has no upkeep trigger")
            .interaction(&[Card::ForceOfWill])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[Prop::Artifact, Card::ForceOfWill])
            .hand(P1, &[Card::PactOfNegation])
            .battlefield(P1, &[Card::Island; 5])
            .actions(&[
                ME.casts(Prop::Artifact),
                ME.passes(),
                THEM.casts(Card::PactOfNegation),
                ME.casts(Card::ForceOfWill),
                ME.targets(Card::PactOfNegation),
                Resolve,
                THEM.has(Zone::Graveyard, Card::PactOfNegation, 1),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                advance_to(2, TurnStep::Draw),
                THEM.life(20),
                THEM.tapped(Card::Island, 0),
            ]),
        // Stifle counters the delayed trigger when it is on the stack at P1's upkeep, so there is
        // no payment to make and no loss.
        Scenario::new("Pact of Negation's upkeep trigger countered by Stifle loses nothing")
            .interaction(&[Card::Stifle])
            .battlefield(P0, &[Card::Plains, Card::Island])
            .hand(P0, &[Prop::Artifact, Card::Stifle])
            .hand(P1, &[Card::PactOfNegation])
            .battlefield(P1, &[Card::Island; 5])
            .actions(&[
                ME.casts(Prop::Artifact),
                THEM.casts(Card::PactOfNegation),
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                ME.casts(Card::Stifle),
                stack(0),
                THEM.tapped(Card::Island, 0),
                THEM.life(20),
                advance_to(2, TurnStep::Draw),
                ME.has(Zone::Graveyard, Card::Stifle, 1),
            ]),
        // Cavern of Souls makes the Elk uncounterable. Pact of Negation resolves with a legal
        // target and counters nothing, and its delayed trigger still comes at P1's next upkeep:
        // declining to pay loses the game.
        Scenario::new("Pact of Negation that can't counter still threatens the upkeep payment")
            .interaction(&[Card::CavernOfSouls])
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Card::CavernOfSouls, Prop::Vanilla])
            .hand(P1, &[Card::PactOfNegation])
            .battlefield(P1, &[Card::Island; 5])
            .actions(&[
                ME.plays(Card::CavernOfSouls),
                ME.chooses_named("Elk"),
                ME.casts(Prop::Vanilla),
                THEM.casts(Card::PactOfNegation),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                THEM.no(),
                wins(ME),
            ]),
    ];
}
