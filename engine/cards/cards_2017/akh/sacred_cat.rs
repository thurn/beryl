// Generated from the card store by `just card header`: notes go below the end marker.
//! Sacred Cat {W}
//! Creature — Cat, 1/1
//!
//! Lifelink
//! Embalm {W} ({W}, Exile this card from your graveyard: Create a token that's a copy of it, except
//! it's a white Zombie Cat with no mana cost. Embalm only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SacredCat
    .keywords(Keywords::LIFELINK)
    .abilities(&[Ability::embalm(mana("{W}"), 0)])
    .excepts(&[EMBALMED])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CAT: &str = Card::SacredCat;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Sacred Cat's embalm makes a white 1/1 Zombie Cat for {W}")
                .battlefield(P0, &[Card::Plains])
                .graveyard(P0, &[CAT])
                .actions(&[
                    ME.activates(CAT, 0),
                    ME.has(Zone::Exile, CAT, 1),
                    Resolve,
                    ME.controls(CAT, 1),
                    ME.tapped(Card::Plains, 1),
                    ME.token_pt(CAT, 1, 1),
                    ME.colored(Zone::Battlefield, CAT, Colors::WHITE),
                ]),
        ];
}
