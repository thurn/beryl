// Generated from the card store by `just card header`: notes go below the end marker.
//! Caves of Chaos Adventurer {3}{R}
//! Creature — Human Barbarian, 5/3
//!
//! Trample
//! When this creature enters, you take the initiative.
//! Whenever this creature attacks, exile the top card of your library. If you've completed a
//! dungeon, you may play that card this turn without paying its mana cost. Otherwise, you may play
//! that card this turn.
// End of the generated card header.

use crate::prelude::*;

/// The condition is read as the card is exiled, so a dungeon completed later in the turn
/// does not make the play free.
pub static CARD: CardDef = Printed::CavesOfChaosAdventurer
    .keywords(Keywords::TRAMPLE)
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS).effect(&take_initiative(you())),
        Ability::triggered(&Trigger::ATTACKS).effect(&sequence(&[
            exile(top_of_library(&you(), 1)),
            if_else(
                Condition::CompletedDungeon(Players::You),
                &permit_cast(
                    you(),
                    those(),
                    Duration::EndOfTurn,
                    CastTerms::PLAIN.played().free(),
                ),
                &permit_cast(you(), those(), Duration::EndOfTurn, CastTerms::PLAIN.played()),
            ),
        ])),
    ])
    .card()
    .creating(&[&crate::designations::THE_INITIATIVE]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
