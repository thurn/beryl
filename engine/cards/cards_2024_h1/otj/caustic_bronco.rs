// Generated from the card store by `just card header`: notes go below the end marker.
//! Caustic Bronco {1}{B}
//! Creature — Snake Horse Mount, 2/2
//!
//! Whenever this creature attacks, reveal the top card of your library and put it into your hand.
//! You lose life equal to that card's mana value if this creature isn't saddled. Otherwise, each
//! opponent loses that much life.
//! Saddle 3 (Tap any number of other creatures you control with total power 3 or more: This Mount
//! becomes saddled until end of turn. Saddle only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;

/// "That card's mana value", lost by you or by each opponent.
const LOST: Amount = Amount::ManaValue(those());

pub static CARD: CardDef = Printed::CausticBronco
    .abilities(&[
        Ability::triggered(&Trigger::ATTACKS).effect(&sequence(&[
            reveal(top_of_library(&you(), 1)),
            return_to_hand(those()),
            if_else(
                Condition::Is(Objects::This, Filter::Not(&Filter::Saddled)),
                &Effect::LoseLife {
                    player: you(),
                    amount: LOST,
                },
                &Effect::LoseLife {
                    player: Players::EachOpponent,
                    amount: LOST,
                },
            ),
        ])),
        Ability::saddle(3),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BRONCO: &str = Card::CausticBronco;

    /// Attacks with Caustic Bronco from the first main phase.
    const ATTACK: [Action; 3] = [
        advance_to(1, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.attacks_with(BRONCO),
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Caustic Bronco attacks unsaddled and you lose life")
            .battlefield(P0, &[BRONCO])
            .library(P0, &[Prop::Flier, Card::Island])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.has(Zone::Hand, Prop::Flier, 1),
                ME.life(17),
                THEM.life(20),
            ]),
        Scenario::new("Caustic Bronco saddled makes each opponent lose life")
            .battlefield(P0, &[BRONCO, Prop::Flier])
            .library(P0, &[Prop::Flier, Card::Island])
            .actions(&[
                ME.activates(BRONCO, 1),
                Resolve,
                ME.tapped(Prop::Flier, 1),
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.life(20),
                THEM.life(17),
            ]),
        Scenario::new("Caustic Bronco saddles again while it is saddled")
            .battlefield(P0, &[BRONCO, Prop::Flier, Prop::FlashCreature])
            .library(P0, &[Prop::Flier, Card::Island])
            .actions(&[
                ME.activates(BRONCO, 1),
                ME.picks(Prop::Flier),
                Resolve,
                ME.can_activate(BRONCO, true),
                ME.activates(BRONCO, 1),
                Resolve,
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                THEM.life(17),
            ]),
        Scenario::new("Caustic Bronco can't saddle with 2 power")
            .battlefield(P0, &[BRONCO, Prop::Vanilla])
            .hand(P0, &[Card::Island])
            .actions(&[ME.can_activate(BRONCO, false)]),
        Scenario::new("Caustic Bronco reveals a land and nobody loses life")
            .battlefield(P0, &[BRONCO])
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                ME.life(20),
            ]),
        Scenario::new("Caustic Bronco reveals a split card and loses both halves' mana value")
            .interaction(&[Card::FireIce])
            .battlefield(P0, &[BRONCO])
            .library(P0, &[Card::FireIce, Card::Island])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.life(16),
            ]),
        Scenario::new("Caustic Bronco reveals a card with X and X is 0")
            .interaction(&[Card::WalkingBallista])
            .battlefield(P0, &[BRONCO])
            .library(P0, &[Card::WalkingBallista, Card::Island])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.life(20),
            ]),
        Scenario::new("Caustic Bronco bounced while saddled still makes opponents lose life")
            .battlefield(P0, &[BRONCO, Prop::Flier])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P1, &[Prop::Removal])
            .library(P0, &[Prop::Flier, Card::Island])
            .actions(&[
                ME.activates(BRONCO, 1),
                Resolve,
                ATTACK[0],
                ATTACK[1],
                THEM.passes(),
                ATTACK[2],
                THEM.casts(Prop::Removal),
                THEM.targets(BRONCO),
                Resolve,
                ME.has(Zone::Hand, BRONCO, 1),
                stack(0),
                ME.life(20),
                THEM.life(17),
            ]),
    ];
}
