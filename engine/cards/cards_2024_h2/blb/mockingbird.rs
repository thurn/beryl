// Generated from the card store by `just card header`: notes go below the end marker.
//! Mockingbird {X}{U}
//! Creature — Bird Bard, 1/1
//!
//! Flying
//! You may have this creature enter as a copy of any creature on the battlefield with mana value
//! less than or equal to the amount of mana spent to cast this creature, except it's a Bird in
//! addition to its other types and it has flying.
// End of the generated card header.

use crate::prelude::*;

static SPENT_ON_THIS: Amount = Amount::ManaSpent(Objects::This);
static COPYABLE: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::ManaValueAtMostOf(&SPENT_ON_THIS),
]);

pub static CARD: CardDef = Printed::Mockingbird
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::replacing(&Replacement::enter_as_copy(
        &COPYABLE,
        Some(ExceptIx::new(0)),
    ))])
    .excepts(&[CopyException(&[
        CopyChange::AddSubtype(Subtype::Bird),
        CopyChange::AddKeywords(Keywords::FLYING),
    ])])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
