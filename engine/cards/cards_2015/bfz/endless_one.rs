// Generated from the card store by `just card header`: notes go below the end marker.
//! Endless One {X}
//! Creature — Eldrazi, 0/0
//!
//! This creature enters with X +1/+1 counters on it.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EndlessOne
    .abilities(&[Ability::replacing(&Replacement::enters_with_counters(
        CounterKind::PlusOne,
        &Amount::X,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[Scenario::new("cast for X=2 it enters as a 2/2")
        .hand(P0, &[Card::EndlessOne])
        .battlefield(P0, &[Card::Island, Card::Island])
        .actions(&[
            ME.casts(Card::EndlessOne),
            ME.x(2),
            Resolve,
            ME.counters(Card::EndlessOne, CounterKind::PlusOne, 2),
            ME.pt(Card::EndlessOne, 2, 2),
        ])];
}
