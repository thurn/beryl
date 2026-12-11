// Generated from the card store by `just card header`: notes go below the end marker.
//! Experiment One {G}
//! Creature — Human Ooze, 1/1
//!
//! Evolve (Whenever a creature you control enters, if that creature has greater power or toughness
//! than this creature, put a +1/+1 counter on this creature.)
//! Remove two +1/+1 counters from this creature: Regenerate it. (The next time this creature would
//! be destroyed this turn, instead tap it, remove it from combat, and heal all damage on it.)
// End of the generated card header.

use crate::prelude::*;

static REMOVE_TWO: [CostPart; 1] = [CostPart::remove_n(CounterKind::PlusOne, 2)];

pub static CARD: CardDef = Printed::ExperimentOne
    .abilities(&[
        Ability::evolve(),
        Ability::activated(Cost::of_parts(&REMOVE_TWO)).effect(&regenerate(this())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
