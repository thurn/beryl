// Generated from the card store by `just card header`: notes go below the end marker.
//! Tonberry {B}
//! Creature — Salamander Horror, 2/1
//!
//! This creature enters tapped with a stun counter on it. (If it would become untapped, remove a
//! stun counter from it instead.)
//! Chef's Knife — During your turn, this creature has first strike and deathtouch.
// End of the generated card header.

use crate::prelude::*;

const ENTERS: [Ability; 2] = enters_tapped_with_counters(&Replacement::enters_with_counters(
    CounterKind::Stun,
    &Amount::Fixed(1),
));

pub static CARD: CardDef = Printed::Tonberry
    .abilities(&[
        ENTERS[0],
        ENTERS[1],
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::TurnOf(you())),
            modifications: &[Modification::AddKeywords(
                Keywords::FIRST_STRIKE.union(Keywords::DEATHTOUCH),
            )],
        }),
    ])
    .flavor_words(&[FlavorWord::new(2, "Chef's Knife")])
    .card();
