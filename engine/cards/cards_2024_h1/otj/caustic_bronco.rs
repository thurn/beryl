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
