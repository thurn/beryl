// Generated from the card store by `just card header`: notes go below the end marker.
//! Timeless Witness {2}{G}{G}
//! Creature — Human Shaman, 2/1
//!
//! When this creature enters, return target card from your graveyard to your hand.
//! Eternalize {5}{G}{G} ({5}{G}{G}, Exile this card from your graveyard: Create a token that's a
//! copy of it, except it's a 4/4 black Zombie Human Shaman with no mana cost. Eternalize only as a
//! sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TimelessWitness
    .abilities(&[
        when_enters(&return_to_hand(target())).target(&TargetSpec::graveyard_card(yours())),
        Ability::eternalize(mana("{5}{G}{G}"), 0),
    ])
    .excepts(&[ETERNALIZED])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WITNESS: &str = Card::TimelessWitness;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Responding to eternalize, the card is already exiled")
            .battlefield(P0, &[Card::Forest; 7])
            .graveyard(P0, &[WITNESS])
            .actions(&[
                ME.activates(WITNESS, 1),
                ME.has(Zone::Graveyard, WITNESS, 0),
                ME.has(Zone::Exile, WITNESS, 1),
            ]),
        Scenario::new("An eternalized Timeless Witness is a black 4/4 that returns a card")
            .battlefield(P0, &[Card::Forest; 8])
            .graveyard(P0, &[WITNESS, Prop::Instant])
            .actions(&[
                ME.activates(WITNESS, 1),
                ME.has(Zone::Exile, WITNESS, 1),
                Resolve,
                Resolve,
                ME.has(Zone::Hand, Prop::Instant, 1),
                ME.controls(WITNESS, 1),
                ME.tapped(Card::Forest, 7),
                ME.token_pt(WITNESS, 4, 4),
                ME.colored(Zone::Battlefield, WITNESS, Colors::BLACK),
            ]),
    ];
}
