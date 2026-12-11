// Generated from the card store by `just card header`: notes go below the end marker.
//! Witherbloom Apprentice {B}{G}
//! Creature — Human Druid, 2/2
//!
//! Magecraft — Whenever you cast or copy an instant or sorcery spell, each opponent loses 1 life
//! and you gain 1 life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WitherbloomApprentice
    .abilities(&[Ability::triggered(&Trigger::casts_or_copies(
        Players::You,
        instant_or_sorcery(),
    ))
    .effect(&sequence(&[
        lose_life(each_opponent(), 1),
        gain_life(you(), 1),
    ]))
    .magecraft()])
    .card();
