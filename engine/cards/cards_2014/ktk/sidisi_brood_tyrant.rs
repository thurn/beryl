// Generated from the card store by `just card header`: notes go below the end marker.
//! Sidisi, Brood Tyrant {1}{B}{G}{U}
//! Legendary Creature — Snake Shaman, 3/3
//!
//! Whenever Sidisi enters or attacks, mill three cards.
//! Whenever one or more creature cards are put into your graveyard from your library, create a 2/2
//! black Zombie creature token.
// End of the generated card header.

use crate::prelude::*;

static ZOMBIE: CardDef = Token::ZombieToken.card();
const MILL_THREE: Effect = mill(you(), 3);
const CREATURES_MILLED: Trigger = Trigger::of(
    TriggerEvent::PutIntoGraveyard {
        from: Some(Zone::Library),
    },
    vellum_card::Subject::A(Filter::Types(Types::CREATURE)),
)
.whose(Players::You)
.batched();

pub static CARD: CardDef = Printed::SidisiBroodTyrant
    .abilities(&[
        when_enters(&MILL_THREE),
        whenever_attacks(&MILL_THREE).in_paragraph_before(),
        Ability::triggered(&CREATURES_MILLED).effect(&create_tokens(you(), &ZOMBIE, 1)),
    ])
    .card()
    .creating(&[&ZOMBIE]);
