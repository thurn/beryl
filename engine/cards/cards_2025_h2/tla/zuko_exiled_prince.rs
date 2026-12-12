// Generated from the card store by `just card header`: notes go below the end marker.
//! Zuko, Exiled Prince {3}{R}
//! Legendary Creature — Human Noble, 4/3
//!
//! Firebending 3 (Whenever this creature attacks, add {R}{R}{R}. This mana lasts until end of
//! combat.)
//! {3}: Exile the top card of your library. You may play that card this turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ZukoExiledPrince
    .abilities(&[
        firebending(3),
        Ability::activated(Cost::mana(mana("{3}"))).effect(&sequence(&[
            exile(top_of_library(&you(), 1)),
            permit_cast(
                you(),
                those(),
                Duration::EndOfTurn,
                CastTerms::PLAIN.played().worded_this_turn(),
            ),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}
