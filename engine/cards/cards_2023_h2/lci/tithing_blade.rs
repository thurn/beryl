// Generated from the card store by `just card header`: notes go below the end marker.
//! Tithing Blade {1}{B}
//! Artifact
//!
//! When this artifact enters, each opponent sacrifices a creature of their choice.
//! Craft with creature {4}{B} ({4}{B}, Exile this artifact, Exile a creature you control or a
//! creature card from your graveyard: Return this card transformed under its owner's control. Craft
//! only as a sorcery.)
//!
//! Consuming Sepulcher
//! Artifact
//!
//! At the beginning of your upkeep, each opponent loses 1 life and you gain 1 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = card_with_shape(
    Card::TithingBlade,
    PrintedShape::TithingBlade,
    &[
        Printed::TithingBlade.abilities(&[
            when_enters(&sacrifice_chosen(each_opponent(), creature(), 1)),
            Ability::craft(Cost::of(
                mana("{4}{B}"),
                &CostPart::craft(Chosen::materials(creature(), Measure::Count(1))),
            )),
        ]),
        Printed::ConsumingSepulcher.abilities(&[Ability::triggered(&Trigger::step(
            TurnStep::Upkeep,
            Players::You,
        ))
        .effect(&sequence(&[
            lose_life(each_opponent(), 1),
            gain_life(you(), 1),
        ]))]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
