// Generated from the card store by `just card header`: notes go below the end marker.
//! Young Pyromancer {1}{R}
//! Creature — Human Shaman, 2/1
//!
//! Whenever you cast an instant or sorcery spell, create a 1/1 red Elemental creature token.
// End of the generated card header.

use crate::prelude::*;

pub static ELEMENTAL: CardDef = Token::ElementalToken.card();

pub static CARD: CardDef = Printed::YoungPyromancer
    .abilities(&[
        Ability::triggered(&Trigger::casts(Players::You, instant_or_sorcery()))
            .effect(&create_tokens(you(), &ELEMENTAL, 1)),
    ])
    .card()
    .creating(&[&ELEMENTAL]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.34a casts the card using flashback. CR 707.10 says a copy of a spell
        // is not cast, so Fork itself triggers the Pyromancer but its copy does not.
        Scenario::new("Flashback and Fork trigger Young Pyromancer only for cast spells")
            .interaction(&[Card::SnapcasterMage, Card::LightningBolt, Card::Fork])
            .battlefield(
                P0,
                &[
                    Card::YoungPyromancer,
                    Card::Island,
                    Card::Island,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .hand(P0, &[Card::SnapcasterMage, Card::Fork])
            .graveyard(P0, &[Card::LightningBolt])
            .actions(&[
                ME.casts(Card::SnapcasterMage),
                Resolve,
                Resolve,
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                ME.controls("Elemental Token", 1),
                ME.casts(Card::Fork),
                Resolve,
                ME.controls("Elemental Token", 2),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                ME.controls("Elemental Token", 2),
                ME.has(Zone::Exile, Card::LightningBolt, 1),
                THEM.life(14),
            ]),
    ];
}
