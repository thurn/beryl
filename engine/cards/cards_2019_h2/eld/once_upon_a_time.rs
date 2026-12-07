// Generated from the card store by `just card header`: notes go below the end marker.
//! Once Upon a Time {1}{G}
//! Instant
//!
//! If this spell is the first spell you've cast this game, you may cast it without paying its mana
//! cost.
//! Look at the top five cards of your library. You may reveal a creature or land card from among them
//! and put it into your hand. Put the rest on the bottom of your library in a random order.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::OnceUponATime
    .abilities(&[Ability::spell().effect(&dig(
        you(),
        5,
        Taken::MayReveal(Filter::Types(Types::CREATURE.union(Types::LAND))),
        LibraryOrder::Random,
    ))])
    .casting(&[CastingOption::alternative_if(
        &Condition::Compare(
            Amount::SpellsCastThisGame(you()),
            Comparison::Equal,
            Amount::Fixed(0),
        ),
        ManaCost::NONE,
        &[],
    )])
    .card();
