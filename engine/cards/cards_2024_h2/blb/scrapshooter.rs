// Generated from the card store by `just card header`: notes go below the end marker.
//! Scrapshooter {1}{G}{G}
//! Creature — Raccoon Archer, 4/4
//!
//! Gift a card (You may promise an opponent a gift as you cast this spell. If you do, when it
//! enters, they draw a card.)
//! Reach
//! When this creature enters, if the gift was promised, destroy target artifact or enchantment an
//! opponent controls.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::GIFT_A_CARD;

pub static CARD: CardDef = Printed::Scrapshooter
    .keywords(Keywords::REACH)
    .abilities(&[
        Ability::gift_enters(&GIFT_A_CARD),
        Ability::triggered(&Trigger::ENTERS)
            .only_if(&Condition::Paid(CastingKind::Gift))
            .target(&TargetSpec::permanent(Filter::All(&[
                Filter::Types(Types::ARTIFACT.union(Types::ENCHANTMENT)),
                Filter::Whose(&Players::EachOpponent),
            ])))
            .effect(&destroy(target())),
    ])
    .casting(&[CastingOption::Gift])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
